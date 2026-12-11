# Translation status: machine translation with Claude, not yet reviewed by a native speaker. Corrections welcome, see TRANSLATING.md.
#
# Textos de Prostir en español: un archivo para el programa del PC, la ventana de ajustes
# y la aplicación del visor. Lo que falte aquí se toma de en.ftl.
#
# Un id de mensaje empieza por el programa que lo muestra: `pc-` (el programa del PC),
# `window-` (la ventana de ajustes), `headset-` (la aplicación del visor). Un comentario
# `# $name` sobre un mensaje explica sus marcadores. Las formas plurales siguen las reglas
# del idioma ({ $count -> [one] ... *[other] ... }).

language-name = Español

### PC app

## Textos con un número: la palabra toma la forma plural que pide el número

pc-limit-monitors = Máximo { $n } { $n ->
    [one] monitor
   *[other] monitores
}
pc-limit-windows = Máximo { $n } { $n ->
    [one] ventana
   *[other] ventanas
}
pc-limit-physical = Máximo { $n } { $n ->
    [one] pantalla del PC
   *[other] pantallas del PC
}
pc-quality-custom = Personalizada: { $n } Mbit/s
pc-limit-streams = Máximo { $n } { $n ->
    [one] pantalla
   *[other] pantallas
} en total

## src/ctl.rs

pc-ctl-waiting-for-the-headset-asleep = Esperando al visor (en reposo)
# $port (Number): the port Prostir listens on
pc-ctl-port-taken = No está en ejecución: el puerto { $port } lo usa otro programa
pc-ctl-not-running = No está en ejecución
# $why: what the system said
pc-ctl-no-session-bus = Sin bus de sesión: { $why }
pc-ctl-prostir-is-not-running = Prostir no está en ejecución
pc-ctl-no-answer-in-time = Sin respuesta a tiempo
# $path: the file the picture is in
pc-ctl-saved-whole = Guardado: { $path } (escritorio completo)
pc-ctl-saved = Guardado: { $path }
# $id (Number): the new monitor's id
pc-ctl-added-id = Añadido, id { $id }
# $n (Number): seconds left
pc-ctl-pairing-is-open-for = Emparejamiento abierto durante { $n } s
pc-ctl-done = Hecho
pc-ctl-yes = sí
pc-ctl-no = no
pc-ctl-not-asked-yet = sin preguntar
pc-ctl-unknown = desconocido
pc-ctl-not-available = no disponible
pc-ctl-on = activado
pc-ctl-off = desactivado
# $name: the headset's name, $via: USB or Wi-Fi, $n (Number): its virtual monitors
pc-ctl-connected = Conectado: { $name } ({ $via }), monitores: { $n }
pc-ctl-connected-taken-off = Conectado: { $name } ({ $via }, quitado), monitores: { $n }
# $n (Number): the virtual monitors kept
pc-ctl-waiting-for-the-headset-monitors = Esperando al visor, monitores guardados: { $n }
pc-ctl-waiting-for-a-headset = Esperando un visor
# $interface: the network interface, like wlp3s0
pc-ctl-power-saving-is-on-for-this = El ahorro de energía está activado en el Wi-Fi de este PC ({ $interface }): puede retrasar la imagen decenas de ms. Ayuda usar un cable, o este comando: `nmcli connection modify <conexión> 802-11-wireless.powersave 2`
pc-ctl-monitor = monitor
pc-ctl-pc-display = pantalla del PC
pc-ctl-window = ventana
# The state of a display in `monitor list`.
# $state: starting, running, failed, absent, kept, paused or other
# $shown: yes or no for a display of the PC, none for any other
# $primary: yes or no
pc-ctl-display-state = { $state ->
    [starting] iniciando
    [running] en marcha
    [failed] con fallo
    [absent] sin conexión
    [kept] guardado para el visor
    [paused] en pausa
   *[other] { "" }
}{ $shown ->
    [yes] , visible
    [no] , oculto
   *[none] { "" }
}{ $primary ->
    [yes] , principal
   *[no] { "" }
}
# What a display's encoder made, in `monitor list`; each a number with one decimal.
# $fps: frames a second, $repeats: of them repeated, $mbit: the bitrate, $encode: the time to encode a frame, $max: the longest
pc-ctl-stats = { $fps } fotogramas/s ({ $repeats } repetidos), { $mbit } Mbit/s, codificador { $encode } ms (máx. { $max })
# A headset in `headsets`.
# $role: guest or main, $input: yes or no (the mouse and keyboard are allowed), $connected: yes or no
pc-ctl-headset-state = { $role ->
    [guest] invitado
   *[main] principal
}{ $input ->
    [yes] , ratón y teclado
   *[no] { "" }
}{ $connected ->
    [yes] , conectado
   *[no] { "" }
}
pc-ctl-prostir-is-not-running-waiting = Prostir no está en ejecución, esperando
pc-ctl-prostir-is-running = Prostir está en ejecución
# $name: the headset's name, $headset: its key, $via: how it connected
pc-ctl-headset-connected = Visor conectado: { $name } ({ $headset }, { $via })
# $headset: its key, $reason: why it left
pc-ctl-headset-disconnected = Visor desconectado: { $headset } ({ $reason })
pc-ctl-headset-put-on = Visor puesto: { $headset }
pc-ctl-headset-taken-off = Visor quitado: { $headset }
pc-ctl-prostir-did-not-come-on-the = Prostir no apareció en el bus a tiempo
# $how: how it ended, like exit status: 1
pc-ctl-prostir-ended-before-it-started = Prostir terminó antes de arrancar ({ $how })
# A mistake in the words after `prostir ctl`.
# $what: what was expected, one of the keys below
# $given: yes when $word, what came instead (in quotes), is said, else no
pc-ctl-error-expected = Se esperaba { $what ->
    [on-off] on u off
    [preset] un número de preajuste
    [preset-range] un preajuste de 0 a 255
    [display] el id de una pantalla
    [mbit] la tasa de bits en Mbit/s
    [metres] un número de metros
    [monitor] el id de un monitor
    [yaw] el ángulo lateral, en grados
    [pitch] el ángulo hacia arriba, en grados
    [distance] una distancia en metros
    [width] un ancho en metros
    [pc] el número del PC
    [range-of-pc] un número de PC de 0 a 255
    [seen] el número de la disposición
    [profile] el nombre del perfil, o su número como lo lista el menú del visor
    [profile-rename] el número o el nombre del perfil, y luego su nuevo nombre
    [curve] curve flat, gentle o strong
    [monitor-size] WxH
    [monitor-size-scale] WxH, WxH@1.25 o WxH@125%
    [monitor-command] monitor list, add WxH, remove ID, retry ID o primary ID
    [screen] screen show ID o screen hide ID
    [codec] codec h264, hevc o auto
    [sound] sound headset o sound pc
    [forget] un visor (su clave o nombre) o --all
    [input] input on|off HEADSET (su clave o nombre)
    [count] yes, no, unasked o status
   *[place] YAW PITCH, distance METRES o width METRES
}{ $given ->
    [yes] , no { $word }
   *[no] { "" }
}
# $word: what came, in quotes
pc-ctl-error-unexpected = Inesperado: { $word }
pc-ctl-error-no-command = No existe el comando { $word }
pc-ctl-error-twice = { $word } se indica dos veces
pc-ctl-error-flags = --cpu solo funciona con codec, --all solo con forget
# The help of `prostir ctl`: what each command does, beside the command, which stays as it is.
pc-ctl-help-status = qué hace Prostir
pc-ctl-help-watch = qué ocurre, una línea por evento, hasta Ctrl+C
pc-ctl-help-profile = un perfil del visor: su número como lo lista su menú, o su nombre
pc-ctl-help-profile-rename = da al perfil N (su número o un nombre de una palabra) el nombre NEW NAME; sin nombre, vuelve a su número
pc-ctl-help-curve = la curvatura de los monitores en el visor
pc-ctl-help-distance = la distancia de toda la disposición
pc-ctl-help-place = coloca el monitor ID en el visor: su centro YAW grados hacia un lado (la derecha es mayor que 0) y PITCH grados hacia arriba, su distancia y ancho en metros; pc N: un monitor de otro PC, numerado como en `ctl status --json`; seen N: el número de la disposición a la que se refiere (por defecto, la más reciente)
pc-ctl-help-screenshot = una captura de un monitor: dónde se guardó
pc-ctl-help-input = el ratón y el teclado de ese visor (su clave o nombre), permitidos o no
pc-ctl-help-count = contar este PC entre los usuarios (unasked: volver a preguntar)
pc-ctl-help-exit-codes = Códigos de salida: 0 hecho, 1 fallo, 2 Prostir no está en ejecución o no hay ningún visor conectado, 3 sin respuesta a tiempo, 64 argumentos incorrectos.

## src/cli.rs

# `prostir --help`
pc-cli-about = Monitores virtuales para KDE Plasma y Hyprland, enviados a un Meta Quest 3
pc-cli-about-long =
    Monitores virtuales para KDE Plasma y Hyprland, enviados a un Meta Quest 3.

    Sin comando: abre la ventana de ajustes e inicia Prostir en segundo plano si no está en ejecución.
pc-cli-serve = Ejecutar en segundo plano: esperar al visor y atenderlo (así lo inician el arranque automático y systemd).
pc-cli-ctl = Preguntar algo al Prostir en ejecución (`prostir ctl help` lista los comandos).
pc-cli-mcp = Lo mismo por Model Context Protocol en stdin y stdout, para un agente (`claude mcp add prostir -- prostir mcp`).

## src/platform/mod.rs

# A monitor given as `-m 2560x1440` or `-m 3840x2160@1.5`
pc-spec-expected = Se esperaba ANCHOxALTO, como 2560x1440, o ANCHOxALTO@ESCALA, como 3840x2160@1.5
pc-spec-bad-width = El ancho no es un número: { $word }
pc-spec-bad-height = El alto no es un número: { $word }
pc-spec-bad-scale = La escala no es un número: { $word }
# $w, $h (Number): the size in pixels, $scale (Number): the scale, 1 for 100%
pc-spec-out-of-range = El monitor { $w }x{ $h }@{ $scale } está fuera de rango

## src/control.rs

pc-control-no-headset-is-connected = No hay ningún visor conectado
pc-control-headsets-forgotten-not-saved-title = Visores emparejados sin guardar
pc-control-headsets-forgotten-not-saved = Los visores emparejados se han olvidado, pero aún no se ha guardado: Prostir sigue intentándolo y, hasta que lo consiga, un reinicio volvería a confiar en ellos. Comprobar que el disco tiene espacio y que se puede escribir en la carpeta de ajustes

## src/main.rs

pc-main-prostir-in-the-hyprland-config = Prostir en la configuración de Hyprland
pc-main-change-exec-once-prostir-to-exec = Cambiar exec-once = prostir por exec-once = prostir serve: ahora prostir a secas abre la ventana de ajustes.
pc-main-prostir-is-not-running = Prostir no está en ejecución
# $port (Number): the port Prostir listens on
pc-main-port-taken = El puerto { $port } lo usa otro programa.
# $why: what the window said
pc-main-window-failed = La ventana de ajustes se detuvo: { $why }
pc-main-a-monitor-or-encoder-stopped = Un monitor virtual o un codificador se detuvo en el PC
pc-main-headsets-not-saved-at-quit = Prostir se cerró antes de guardar un cambio en los visores emparejados: tras un reinicio, un visor olvidado podría volver a ser de confianza, o un visor podría volver a tener el ratón y el teclado. Revisarlos en la ventana de Prostir, en Visores, tras el próximo inicio

## src/platform/linux/tray.rs

pc-tray-headset-taken-off-streaming-paused = Visor quitado, transmisión en pausa
# $via: how it is connected, USB or Wi-Fi
pc-tray-headset-connected = Visor conectado ({ $via })
pc-tray-waiting-for-the-headset = Esperando al visor…
pc-tray-no-virtual-monitors = Sin monitores virtuales
# $n (Number): how many
pc-tray-virtual-monitors = Monitores virtuales: { $n }
pc-tray-virtual-monitors-mirror = Monitores virtuales: { $n }, una pantalla del PC en el visor
# $code: the code to type in the headset
pc-tray-pairing-code = Código de emparejamiento: { $code }
pc-tray-other-headsets = Otros visores: { $n }
pc-tray-the-desktop-does-not-respond = El escritorio no responde
pc-tray-no-access-to-the-desktop = Sin acceso al escritorio: ver la ventana de ajustes
pc-tray-headset-microphone-no-permission = Micrófono del visor: sin permiso
# $percent (Number): 0 to 100
pc-tray-headset-battery = Batería del visor: { $percent } %
pc-tray-headset-battery-charging = Batería del visor: { $percent } %, cargando
pc-tray-bring-the-monitors-in-front = Traer los monitores al frente
pc-tray-no-limits = Sin límites
pc-tray-video-quality = Calidad de vídeo
pc-tray-sharper-text-about-2-ms-more = Texto más nítido (unos 2 ms más)
pc-tray-count-this-pc-among-users = Contar este PC entre los usuarios
pc-tray-start-with-the-system = Iniciar con el sistema
pc-tray-settings = Ajustes…
pc-tray-stop-pairing = Detener emparejamiento
pc-tray-pair-a-new-headset = Emparejar un visor nuevo
pc-tray-forget-paired-headsets = Olvidar los visores emparejados
pc-tray-quit = Salir
pc-tray-allow-input = Permitir que { $name } controle el ratón y el teclado
pc-tray-quality-economy = Económica: 15 Mbit/s
pc-tray-quality-normal = Normal: 30 Mbit/s
pc-tray-quality-high = Alta: 50 Mbit/s
pc-tray-quality-usb-large = Por USB: { $n } Mbit/s para monitores de 2560x1440 o más
# $label: the name of a menu item, $state: `on` or `off`
pc-tray-with-state = { $label }: { $state ->
    [on] activado
   *[off] desactivado
}

## src/platform/linux/kde/access.rs

pc-kde-needs-wayland = Prostir necesita una sesión de Plasma con Wayland, y esta usa X11. Cerrar la sesión y elegir "Plasma (Wayland)" en la pantalla de inicio de sesión.
pc-kde-needs-shortcut-installed = KWin no da a Prostir acceso a la pantalla, porque ningún acceso directo de aplicación nombra este programa. Instalar Prostir desde su paquete (en Nix: nix profile install, o añadirlo a la configuración del sistema), para que exista su acceso directo, y luego cerrar sesión e iniciarla una vez. Si ya está instalado, cerrar sesión e iniciarla una vez. Plasma 6.8 o posterior no necesita acceso directo.
# $exe: the path of the program that runs
pc-kde-needs-shortcut-built = KWin no da a esta copia de Prostir acceso a la pantalla, porque ningún acceso directo de aplicación la nombra. En la carpeta del código fuente, ejecutar: scripts/install-kde-shortcut.sh '{ $exe }' y volver a iniciar Prostir. Si ya hay un acceso directo instalado, cerrar sesión e iniciarla una vez. Plasma 6.8 o posterior no necesita acceso directo.
# $version: KWin's version, like 6.5.6
pc-kde-version = (KWin { $version })
pc-kde-sandboxed = KWin { $version } no da a Prostir acceso a la pantalla, porque el programa se ejecuta en un sandbox (Flatpak o Snap). Ejecutar Prostir desde su paquete o desde una compilación, fuera de un sandbox.
pc-kde-not-offered = KWin no ofrece a Prostir su interfaz de screencast. Si Plasma se acaba de actualizar, cerrar sesión e iniciarla una vez.

## src/platform/linux/sway/mod.rs

pc-sway-no-screencopy = Sway no deja que Prostir capture sus salidas (wlr-screencopy), así que no se pueden mostrar ni los monitores virtuales ni las pantallas de este PC.

## src/platform/linux/gnome/mod.rs

pc-gnome-no-windows = En GNOME, las ventanas y el foco necesitan una extensión de GNOME Shell, que esta versión de Prostir no tiene.

## src/platform/linux/desktop.rs

# $desktop: the name of the desktop, like Wayfire
pc-desktop-not-supported-yet = Prostir aún no es compatible con { $desktop }. Funciona en KDE Plasma, GNOME, Hyprland y Sway.

## src/platform/linux/dialogs.rs

pc-dialogs-a-headset-wants-to-connect-type =
    Un visor quiere conectarse.
    Escribir el código que muestra:
pc-dialogs-code-from-the-headset = { "Código del visor: " }

## src/platform/linux/autostart.rs

pc-autostart-starting-with-hyprland = Inicio con Hyprland
pc-autostart-for-prostir-to-wait-for-the = Para que Prostir espere al visor tras iniciar sesión, añadir esta línea a la configuración de Hyprland: exec-once = prostir serve
pc-autostart-starting-with-sway = Inicio con Sway
pc-autostart-add-to-the-sway-config = Para que Prostir espere al visor tras iniciar sesión, añadir esta línea a la configuración de Sway: exec prostir serve

## src/platform/windows/audio.rs

pc-windows-no-sound-to-the-headset-yet = El sonido del PC aún no llega al visor en Windows
pc-windows-no-microphone-yet = El micrófono del visor aún no llega a Windows

## src/platform/windows/system.rs

pc-windows-does-not-run-yet = Prostir aún no funciona en Windows
pc-windows-no-screenshots-yet = Las capturas de pantalla aún no se hacen en Windows

## src/platform/windows/watcher.rs

pc-windows-no-system-holds-the-sockets = En Windows ningún servicio del sistema mantiene los sockets de Prostir
pc-windows-the-watcher-does-not-run-yet = El vigilante de los sockets aún no funciona en Windows

## src/platform/local_api.rs

pc-local-api-prostir-is-quitting = Prostir se está cerrando

## src/local.rs

# $max (Number): the longest name, in bytes
pc-local-a-profile-s-name-is-too = El nombre de un perfil es demasiado largo: { $max } { $max ->
    [one] byte
   *[other] bytes
} como máximo
# $why: what the encoder of the command said
pc-local-the-command-does-not-fit = El comando no cabe: { $why }
pc-local-it-did-not-work = No funcionó
pc-local-no-headset-is-connected = No hay ningún visor conectado
pc-local-commands-from-the-pc-go-to = Los comandos del PC van al visor principal; hay un invitado conectado
pc-local-the-code-six-digits = El código: seis dígitos
pc-local-no-headset-is-waiting-for-a = Ningún visor espera un código
pc-local-a-screenshot-is-taken-while-the = Una captura se hace mientras los monitores están en el escritorio
pc-local-no-picture-while-a-pairing-code-is-good = Sin imagen mientras un código de emparejamiento sea válido, porque podría mostrar el código: intentar de nuevo cuando se use o tras 5 minutos
pc-local-the-monitors-left-the-desktop-before = Los monitores salieron del escritorio antes de la captura
pc-local-quality-5-to-100-mbit-s = Calidad: de 5 a 100 Mbit/s
pc-local-starting-with-the-session-is-not = El inicio con la sesión no se configura desde aquí en este PC
pc-local-the-headset-microphone-is-switched = El micrófono del visor se activa solo desde el visor
pc-local-monitors-are-placed-while-they-are = Los monitores se colocan mientras están en el escritorio
pc-local-the-headset-s-volume-is-changed = El volumen del visor se cambia mientras está conectado
pc-local-this-headset-s-volume-is-not = El volumen de este visor no se cambia desde el PC, solo con sus botones
# $which: the key or name that was asked for
pc-local-no-paired-headset = Ningún visor emparejado: { $which }
pc-local-several-headsets-have-this-name-give = Varios visores tienen este nombre: indicar su clave
pc-local-access-line-mistyped = La línea de acceso de este visor en headsets.txt tiene un error: corregirla primero
pc-local-forgetting-not-saved = El visor se ha olvidado, pero aún no se ha guardado: Prostir sigue intentándolo y, hasta que lo consiga, un reinicio volvería a confiar en él. Comprobar que el disco tiene espacio y que se puede escribir en la carpeta de ajustes
pc-local-input-off-not-saved = El ratón y el teclado están desactivados para este visor, pero aún no se ha guardado: Prostir sigue intentándolo y, hasta que lo consiga, un reinicio volvería a permitirlos. Comprobar que el disco tiene espacio y que se puede escribir en la carpeta de ajustes
pc-local-the-headset-s-system-does-not = El sistema del visor no le permite grabar su micrófono
# $pid (Number): the program's process number
pc-local-prostir-is-already-running-pid = Prostir ya está en ejecución (proceso { $pid }), pero no en este bus de sesión: su ventana se abre desde la sesión en la que se inició
pc-local-prostir-is-already-running = Prostir ya está en ejecución, pero no en este bus de sesión: su ventana se abre desde la sesión en la que se inició
pc-local-this-prostir-was-started-by-another = Este Prostir lo inició otro que no encontró ninguno en ejecución: no inicia ningún otro
pc-local-the-headset-does-not-show-its-arrangement = El visor no muestra su disposición al PC
pc-local-give-both-angles-or-neither = Indicar los dos ángulos, lateral y vertical, o ninguno
pc-local-an-angle-is-out-of-range = El ángulo lateral va hasta 180 grados a cada lado, el vertical hasta 90
pc-local-a-length-is-a-number-of-metres = Una distancia o un ancho es un número de metros mayor que 0
pc-local-give-the-angles-a-distance-or-a-width = Nada que cambiar: indicar los ángulos, una distancia o un ancho
pc-local-the-arrangement-is-not-the-one-this-went-by = La disposición ya no es aquella a la que se refería esta petición
pc-local-the-distance-is-outside-what-the-headset-allows = La distancia está fuera de lo que permite el visor
pc-local-no-monitors-yet = El PC aún no tiene monitores
pc-local-volume-0-to-100 = El volumen es un número de 0 a 100

## src/pairing.rs

pc-pairing-wrong-pairing-codes = Códigos de emparejamiento incorrectos
pc-pairing-someone-typed-wrong-codes-several = Alguien escribió códigos incorrectos varias veces. Los nuevos intentos deben esperar.
# $n (Number): minutes
pc-pairing-too-many-wrong-codes-try-again = Demasiados códigos incorrectos. Intentar de nuevo en { $n } min.
pc-pairing-another-headset-is-pairing-with-this = Otro visor se está emparejando con este PC ahora mismo. Intentar de nuevo en un minuto.
pc-pairing-pairing-is-not-open-on = El emparejamiento no está abierto en este PC. En el PC, abrir el menú de Prostir, elegir "Emparejar un visor nuevo" e intentar de nuevo.
pc-pairing-no-code-was-typed-on-the = No se escribió ningún código en el PC
pc-pairing-the-pc-has-no-dialog-for = El PC no tiene un diálogo para el código. Elegir "La otra forma: código en el PC, escribirlo aquí".
pc-pairing-headset = Visor
pc-pairing-headset-paired = Visor emparejado
# $name: the headset's name
pc-pairing-can-connect-now = { $name } ya puede conectarse.
pc-pairing-pairing-a-headset = Emparejando un visor
pc-pairing-type-this-code-in-the-headset = Escribir este código en el visor: { $code }
pc-pairing-update-prostir-on-the-pc = Actualizar Prostir en el PC
# $headset, $pc: the versions of the app in the headset and on the PC
pc-pairing-the-headset-app-is-newer = La aplicación del visor es más nueva: { $headset }, el PC tiene { $pc }. prostir.ishawyha.dev
pc-pairing-update-prostir-in-the-headset = Actualizar Prostir en el visor
pc-pairing-the-headset-app-is-older = La aplicación del visor es más antigua: { $headset }, el PC tiene { $pc }.
# $pc: the version on the PC; the headset did not say its own
pc-pairing-the-headset-app-is-older-unknown = La aplicación del visor es más antigua. El PC tiene { $pc }.
pc-pairing-the-headset-and-pc-builds-are = Las compilaciones del visor y del PC son de versiones distintas de la rama
pc-pairing-the-headset-has = El visor tiene { $headset }, el PC tiene { $pc }. Actualizar ambos.

## src/sessions.rs

pc-sessions-this-pc-no-longer-trusts-this = Este PC ya no confía en este visor. Volver a emparejarlos.
pc-sessions-another-headset-is-already-connected = Otro visor ya está conectado a este PC.

## src/session/mod.rs

# $percent (Number): 0 to 100
pc-session-headset-battery = Batería del visor: { $percent } %.
pc-session-the-headset-battery-is-low = La batería del visor está baja
pc-session-the-headset-takes-no-commands = El visor no acepta comandos
pc-session-the-headset-does-not-answer = El visor no responde
pc-session-the-headset-disconnected = El visor se desconectó
pc-session-the-desktop-does-not-respond = El escritorio no responde
pc-deskside-the-desktop-worker-stopped = El trabajo de Prostir con el escritorio se detuvo en el PC: los monitores no estarán hasta que Prostir se inicie de nuevo

## src/input/mod.rs

pc-input-not-allowed = Controlar el ratón desde el visor no está permitido en este PC. Se puede permitir de nuevo cuando Prostir se reinicie.
pc-input-unavailable = El escritorio del PC no pudo abrir su entrada. Los clics desde el visor no hacen nada por ahora.
pc-input-ask-title = Ratón y teclado
pc-input-ask = { $name } quiere controlar el ratón y el teclado de este PC. ¿Permitir?
pc-input-ask-plain = { $name } quiere controlar el ratón y el teclado de este PC. Se puede permitir en la ventana de Prostir, en Visores.
pc-input-ask-allow = Permitir
pc-input-ask-later = Ahora no
pc-input-a-headset = Visor

## src/wake.rs

pc-wake-new-headset-nearby = Visor nuevo cerca
pc-wake-pair-it = ¿Emparejarlo?
pc-wake-pair = Emparejar
pc-wake-to-pair-it-choose-pair-a = Para emparejarlo, elegir "Emparejar un visor nuevo" en el menú de Prostir.

## src/errors.rs

pc-errors-the-pc-cannot-do-this = El PC no puede hacer esto
pc-errors-this-headset-is-not-allowed-to = Este visor no tiene permiso para hacer esto
pc-errors-no-such-display = No existe esa pantalla
# $w, $h (Number): the size in pixels, $scale (Number): the scale in percent
pc-errors-the-pc-does-not-make-a = El PC no crea un monitor de { $w }x{ $h } { $scale } %
pc-errors-the-last-monitor-cannot-be-removed = No se puede quitar el último monitor
pc-errors-no-active-window-on-the-pc = No hay ninguna ventana activa en el PC
pc-errors-the-pc-s-desktop-did-not = El escritorio del PC no lo hizo
pc-errors-the-encoder-did-not-start = El codificador no arrancó
pc-errors-the-picture-could-not-be-taken = No se pudo tomar la imagen
pc-errors-the-sound-could-not-be-switched = No se pudo cambiar el sonido
pc-errors-the-mouse-is-on-none-of = El ratón no está en ninguna de las pantallas
pc-errors-a-value-out-of-range = Un valor fuera de rango
pc-errors-the-pc-s-screen-is-locked = La pantalla del PC está bloqueada

## src/displays/arrange.rs

pc-displays-arrange-the-order-does-not-match-the = El orden no coincide con los monitores

## src/displays/encoding.rs

# $n (Number): how many more displays have a note
pc-displays-encoding-more = (+{ $n } más)
# $w, $h (Number): the picture's size in pixels, $codec: the codec's name
pc-displays-encoding-is-larger-than-the-headset-decodes = { $w }x{ $h } es mayor de lo que el visor decodifica en { $codec }

## src/displays/parts.rs

# $n (Number): how many it takes
pc-displays-parts-more-streams-than-the-headset-takes = más flujos de los que admite el visor ({ $n })

## src/displays/sound.rs

pc-displays-sound-the-microphone-is-not-ready-yet = El micrófono aún no está listo

## src/encoder/choice.rs

# $encoder: the encoder's name, $max (Number): the sessions it opens at most
pc-encoder-choice-already-has = { $encoder }: ya tiene { $max } { $max ->
    [one] sesión abierta
   *[other] sesiones abiertas
}, el máximo que admite
# $encoder: the encoder's name, $why: what it said
pc-encoder-choice-did-not-start = { $encoder }: no arrancó: { $why }
pc-encoder-cannot-turn-over = esta tarjeta gráfica no puede invertir la imagen para el visor
# What a display's encoder is, when it is not the best for it.
# $encoder: its name, with the codec; $cpu, $copies, $reasons: yes or no
# $why: the encoders passed over and why, separated by semicolons
pc-encoder-note = { $encoder }{ $cpu ->
    [yes] , codificación en la CPU
   *[no] { "" }
}{ $copies ->
    [yes] , los fotogramas pasan por la CPU
   *[no] { "" }
}{ $reasons ->
    [yes] { " " }({ $why })
   *[no] { "" }
}

## src/encoder/probe.rs

pc-encoder-probe-no-video-encoder-on-the-pc = No hay ningún codificador de vídeo en el PC. Intel o AMD: instalar el plugin VA de GStreamer (gst-plugin-va o gst-plugins-bad) y un controlador VA. NVIDIA: el controlador de NVIDIA y nvcodec de gst-plugins-bad. Cualquier gráfica: gst-plugins-ugly (x264, codificación en la CPU).

## src/worker/run/encoders.rs

# $n (Number): how many
pc-worker-run-encoders-encoders-do-not-respond-no-more = { $n ->
    [one] { $n } codificador no responde: no se inician más
   *[other] { $n } codificadores no responden: no se inician más
}
# $n (Number): how many times
pc-worker-run-encoders-did-not-respond-times = no respondió { $n } { $n ->
    [one] vez
   *[other] veces
}
pc-worker-run-encoders-the-source-of-the-frames-fails = falla el origen de los fotogramas
pc-worker-run-encoders-no-encoder-for-this-output = no hay codificador para esta salida
# $number (Number): the monitor's number
pc-worker-run-encoders-another-program-keeps-changing-the = Otro programa sigue cambiando el tamaño del monitor { $number }. Compartir una ventana de aplicación en lugar del monitor, y luego quitar el visor y volver a ponerlo.
pc-worker-run-encoders-monitor-size = Tamaño del monitor
# $used, $asked: codec names, like H.264 and HEVC
pc-worker-run-encoders-kept = se mantuvo { $used }: { $asked } no arrancó

## src/worker/run/outputs.rs

pc-worker-run-outputs-its-output-on-the-desktop-is = su salida en el escritorio ya no existe
# $number (Number): the monitor's number
pc-worker-run-outputs-a-screen-sharing-program-changed-the = Un programa para compartir pantalla cambió el tamaño del monitor { $number }. Ya se restauró, pero lo compartido puede saltar. Para evitarlo, comparte una ventana en lugar del monitor.
pc-worker-run-outputs-screen-sharing = Compartir pantalla

## src/worker/run/tests.rs

pc-worker-run-tests-kept-h-264-hevc-did-not = se mantuvo H.264: HEVC no arrancó

## src/platform/linux/audio.rs

pc-audio-prostir-headset = Visor Prostir
pc-audio-prostir-internal = Prostir (interno)
pc-audio-prostir-headset-microphone = Micrófono del visor Prostir

## src/platform/sound.rs

# $name: the driver, $url: where to get it, $device: the device to choose
pc-sound-needs-driver = Necesita el controlador { $name }: { $url }. Una vez instalado, elegir “{ $device }” como micrófono en los programas.

### Settings window

## Páginas

window-nav-overview = Resumen
window-nav-monitors = Monitores
window-nav-headsets = Visores
window-nav-sound = Sonido
window-nav-quality = Calidad
window-nav-look = Aspecto
window-quit-prostir = Salir de Prostir
window-close-note-title = Prostir sigue en ejecución
window-close-note = Prostir sigue en ejecución en la bandeja. Para abrirlo de nuevo: el icono de Prostir en el menú o en la bandeja.
window-nav-first-run = Primeros pasos

## La línea de estado bajo las páginas

window-side-loading = Conectando con Prostir
window-side-connected = { $name } conectado
window-side-taken-off = { $name } quitado
window-side-connecting = Conectando { $name }
window-side-waiting = Esperando un visor
window-side-failed = No se añadió un monitor
window-side-not-running = Prostir no está en ejecución
window-side-silent = Prostir no responde
window-side-old = Prostir es más antiguo que esta ventana
window-side-no-headsets = Aún no hay visores

## Resumen

window-ov-title = Resumen
window-ov-connected-title = Visor conectado
window-ov-connected-wifi = { $name } por Wi-Fi. Monitores en el visor: { $count }.
window-ov-connected-usb = { $name } por cable USB. Monitores en el visor: { $count }.
window-ov-wifi-power-save = El ahorro de energía está activado en el Wi-Fi de este PC ({ $interface }). Puede retrasar la imagen decenas de milisegundos. Ayuda usar un cable, o desactivar el ahorro de energía para esta conexión.
window-ov-taken-off-title = Visor quitado
window-ov-taken-off-body = { $name } está en pausa: los monitores esperan hasta que el visor vuelva a ponerse.
window-ov-battery = batería del visor
window-ov-charging = cargando
window-ov-fact-sound = Sonido del PC
window-ov-fact-mic = Micrófono del visor
window-ov-fact-profile = Perfil
window-ov-profile-none = Ninguno
window-ov-connecting-title = Conectando { $name }
window-ov-connecting-body = El visor encontró este PC. Estableciendo una conexión cifrada.
window-ov-waiting-title = Esperando un visor
window-ov-waiting-body = Abrir Prostir en el visor cerca de este PC. El visor encuentra el PC por sí solo cuando ambos están en la misma red.
window-ov-failed-title = No se añadió un monitor
window-ov-failed-body = { $name }: { $reason } Los demás monitores funcionan.
window-ov-failed-no-reason = No se añadió { $name }. Los demás monitores funcionan.
window-ov-retry = Reintentar
window-ov-open-monitors = Ir a monitores
window-ov-no-headsets-title = Emparejar el primer visor
window-ov-no-headsets-body = Este PC aún no conoce ningún visor. Una guía de cuatro pasos explica cómo hacerlo.
window-ov-no-headsets-go = Empezar primeros pasos
window-ov-pair-new = Emparejar un visor nuevo
window-ov-problems = Requiere atención
window-ov-monitors = Monitores en el visor
window-ov-monitors-empty = Los monitores aparecen aquí cuando un visor se conecta.
window-ov-pc = Este PC
window-ov-pc-name = Nombre en la red
window-ov-pc-desktop = Escritorio
window-ov-autostart = Iniciar con el sistema
window-ov-autostart-desc = Prostir espera al visor después de iniciar sesión. No se abre ninguna ventana.
window-ov-autostart-here-not = Se configura con el escritorio de este PC.
window-ov-counting = Contar este PC entre los usuarios
window-ov-counting-desc = Una vez al día, una petición que solo dice que se usó Prostir: sin nombre, sin dirección, sin ajustes.

## La pregunta sobre el recuento, hasta que se responde

window-count-ask-title = ¿Contar este PC entre los usuarios de Prostir?
window-count-ask-body = Prostir es gratuito y no tiene anuncios. El número de PC en los que funciona es la única forma de saber si merece seguir desarrollándolo. Una vez al día envía la fecha y nada más; la primera vez también indica que Prostir se instaló. No se envía ningún dato personal.
window-count-ask-later = Se envía mediante GoatCounter. No se envía nada a menos que se responda Sí. La respuesta se puede cambiar en cualquier momento en la página Resumen o en la bandeja.
window-count-ask-yes = Sí
window-count-ask-no = No
window-count-ask-yes-name = Sí, contar este PC
window-count-ask-no-name = No, no contar este PC
window-count-ask-privacy = Política de privacidad
window-count-ask-privacy-url = https://prostir.ishawyha.dev/privacy.html#counting

## Cómo va un monitor

window-state-streaming = Transmitiendo
window-state-starting = Iniciando
window-state-failed = No añadido
window-state-absent = No conectado
window-state-paused = En pausa
window-state-kept = Esperando al visor
window-state-shown = Visible en el visor
window-state-hidden = Oculto

## Valores cortos

window-sound-in-headset = En el visor
window-sound-on-pc = En el PC
window-on = Activado
window-off = Desactivado
window-percent = { $n } %
window-decimal-separator = ,

## Prostir no está en ejecución

window-loading-title = Conectando con Prostir
window-nr-title = Prostir no está en ejecución
window-nr-body = Los ajustes vienen de Prostir ejecutándose en segundo plano. Iniciarlo, y esta ventana se actualiza sola.
window-nr-start = Iniciar Prostir
window-nr-starting = Iniciando Prostir
window-nr-failed-title = Prostir no se inició
window-nr-failed-body = Ejecutar prostir en una terminal para ver qué lo detiene.
window-nr-no-program = No se encontró el programa prostir. Comprobar que Prostir esté instalado.
window-nr-old-title = Este Prostir es más antiguo que la ventana
window-nr-old-body = Prostir está en ejecución, pero esta versión no funciona con la ventana de ajustes. Actualizar Prostir y volver a intentarlo.
window-nr-retry = Reintentar
window-nr-silent-title = Prostir no responde
window-nr-silent-body = Prostir está en ejecución, pero no respondió a esta ventana. La ventana vuelve a preguntar sola.
window-nr-no-bus = No hay bus de sesión D-Bus, así que esta ventana no puede comunicarse con Prostir.

## Monitores

window-mon-title = Monitores
window-mon-sub = Como los ve el escritorio del PC: el ratón pasa de un monitor a otro donde se tocan.
window-mon-sub-around = Cómo se disponen los monitores alrededor en el visor. El visor coloca cada uno al alcance de la mano.
window-mon-flat = Plano
window-mon-arc = Alrededor
window-mon-hint-flat = Arrastrar un monitor, o seleccionarlo y moverlo con las teclas de flecha. Se pega a su vecino.
window-mon-hint-flat-headset = El visor define la disposición mientras está conectado. Para cambiarla, usar la vista Alrededor.
window-mon-hint-around = Arrastrar un monitor, o seleccionarlo y moverlo con las teclas de flecha; Mayús da pasos mayores. Se pega a su vecino.
window-mon-ahead = Justo delante
window-mon-other-pc = Otro PC
# $pc (String): the other PC's name; $n (Number): the monitor's place among that PC's monitors
window-mon-other-n = { $pc } { $n }
# $n (String): a distance in metres, such as 1.4
window-mon-metres = { $n } m
# $n (String): a size in inches, such as 43
window-mon-inches = { $n }″
window-mon-distance = Distancia
window-mon-distance-all = Todos los monitores juntos
window-mon-diagonal = Tamaño
window-mon-held = Este monitor está en una mano en el visor. Se puede mover cuando se suelte.
window-mon-arrange = Disposición
window-mon-mode = Distribución
window-mon-mode-around = A mi alrededor
window-mon-mode-wall = Pared
window-mon-mode-lying = Acostado
window-mon-curve = Curvatura
window-mon-curve-flat = Plana
window-mon-curve-gentle = Suave
window-mon-curve-strong = Fuerte
window-mon-curve-none = Este visor no dibuja monitores curvos.
window-mon-follow = Seguir mi cabeza
window-mon-cinema = Cine
window-mon-locked = Bloqueado
window-mon-line-up = Alinear
window-mon-in-front = Delante de mí
window-mon-reset = Restablecer
window-mon-reset-ask = ¿Restablecer la disposición? Los monitores quedarán delante, como los coloca la distribución, con el tamaño estándar.
window-mon-edit-waiting = Aparece cuando el visor se conecta.
window-mon-edit-lacks = Este visor no deja que el PC cambie su disposición. Actualizar Prostir en el visor.
window-mon-edit-off = El visor no está conectado. Se muestra la disposición, pero no se puede cambiar.
window-mon-edit-cinema = El modo Cine está activado. Para mover monitores, desactivarlo.
window-mon-edit-stale = Acaba de moverse un monitor en el visor. La vista se actualizó; intentar de nuevo.
window-mon-edit-busy = Ahora no: hay un monitor en una mano, o el modo Cine está activado.
window-mon-edit-slow = El visor no responde.
window-mon-empty = Aún no hay monitores que mostrar.
window-mon-selected = Monitor seleccionado
window-mon-none = Seleccionar un monitor en el mapa.
window-mon-size = { $w } × { $h }
window-mon-size-scaled = { $w } × { $h }, escala { $scale } %
window-mon-size-at-scale = { $w } × { $h } · { $scale } %
window-mon-scale = Escala
window-mon-scale-auto-desc = Mientras el visor está conectado, elige la escala según el tamaño con que muestra el monitor.
window-mon-scale-percent = Escala, %
window-mon-scale-auto = Auto
# $scale (Number): the scale chosen for the monitor, percent
window-mon-scale-auto-at = Auto, { $scale } %
window-mon-main = Monitor principal
window-mon-main-desc = El panel y las ventanas nuevas van aquí.
window-mon-remove = Quitar monitor
window-mon-remove-named = Quitar { $name }
window-mon-in-headset = En el visor
window-mon-shown = Visible
window-mon-hidden = Oculto
window-mon-laptop = Pantalla del portátil
window-mon-pc-screen = Pantalla del PC
window-mon-add = Añadir monitor
window-mon-add-desc = Un monitor nuevo aparece junto a los demás.
window-mon-placing = { $name }: colocándose…
window-mon-add-full = Se ha alcanzado el límite. Monitores en el visor: { $max }.
window-mon-add-offline = El monitor aparece en el visor cuando este se conecta.
window-mon-failed = No añadido: { $reason }
window-mon-kept = Esperando al visor
window-mon-kept-desc = Guardados para el próximo visor: aparecen cuando se conecta.

## Visores

window-hs-title = Visores
window-hs-sub = Visores en los que este PC confía. Un visor nuevo necesita un código solo una vez.
# $address (String): the PC's addresses, separated by commas
window-hs-address = Dirección de este PC, para un visor que no lo encuentra por sí solo: { $address }
window-hs-now = Conectado ahora
window-hs-last = Última conexión { $when }
window-hs-never = Última conexión: desconocida
window-hs-app = Prostir { $app }, clave { $key }
window-hs-key = Clave { $key }
window-hs-input = Control del ratón y el teclado
window-hs-input-desc = Clics, la rueda, toques y el ratón que sigue la mirada desde este visor.
window-hs-input-ask = { $name } quiere controlar el ratón y el teclado de este PC. ¿Permitir?
window-hs-input-allow = Permitir
window-hs-input-later = Ahora no
window-ago-now = justo ahora
window-ago-minutes = { $n ->
    [one] hace { $n } minuto
   *[other] hace { $n } minutos
}
window-ago-hours = { $n ->
    [one] hace { $n } hora
   *[other] hace { $n } horas
}
window-ago-days = { $n ->
    [one] hace { $n } día
   *[other] hace { $n } días
}
window-hs-forget = Olvidar
window-hs-forget-named = Olvidar { $name }
window-hs-forget-ask = ¿Olvidar { $name }? Para volver a conectarse, necesitará un código.
window-hs-cancel = Cancelar
window-hs-empty-title = Aún no hay visores emparejados
window-hs-empty-body = Abrir Prostir en el visor cerca de este PC y emparejarlos con un código.
window-hs-pair-hint = Para emparejar un visor nuevo, abrir Prostir en él cerca de este PC: el PC muestra aquí un código para escribir en el visor.
window-hs-guest-name = { $name } (invitado)
window-hs-profiles = Perfiles en { $name }
window-hs-profile-n = Perfil { $n }
window-hs-profile-in-use = En uso ahora
window-hs-profile-rename = Renombrar
window-hs-profile-rename-named = Renombrar { $name }
window-hs-profile-name = Nombre nuevo para { $name }
window-hs-profile-save = Guardar
window-hs-profile-number = Un nombre no puede ser solo un número: el número es la posición del perfil.
window-hs-profiles-note = El nombre se muestra en el menú del visor. Un nombre vacío recupera el número.

## Emparejamiento

window-pair-title = Emparejamiento abierto
window-pair-left = Quedan { $time }
window-pair-wait = Abrir Prostir en el visor nuevo cerca de este PC. El visor encuentra el PC y muestra un código o lo pide desde aquí.
window-pair-waiting = Esperando al visor nuevo
window-pair-type = { $name } muestra un código. Escribirlo aquí:
window-pair-pc-code = Escribir este código en el visor:
window-pair-code = Código del visor
window-pair-go = Emparejar
window-pair-checking = Comprobando el código
window-pair-stop = Detener emparejamiento
window-pair-attempt = { $name } se está emparejando ahora.
window-pair-stop-attempt = Detener este intento
window-pair-wrong = El código no coincide. Comprobar los dígitos en el visor y escribirlo de nuevo.
window-pair-done = { $name } está emparejado. Desde ahora se conecta solo.
window-pair-expired = Se acabó el tiempo de emparejamiento. Abrirlo de nuevo cuando el visor esté cerca.
window-pair-reopen = Abrir de nuevo
window-pair-close = Cerrar
# $address (String): the PC's addresses, separated by commas
window-pair-address = Si el visor no encuentra el PC por sí solo, escribir en él la dirección del PC: { $address }
window-pair-firewall = ¿El visor no ve el PC? Permitir los puertos 47830/tcp y 47831/udp en el cortafuegos.

## Sonido

window-snd-title = Sonido
window-snd-sub = El sonido del PC y el micrófono del visor.
window-snd-where = Dónde suena el sonido del PC
window-snd-where-desc = En el visor: los altavoces del PC se silencian mientras el visor está conectado.
window-snd-volume = Volumen
window-snd-volume-desc = Igual que en los botones del visor y en el sistema.
window-snd-volume-off = El volumen se puede cambiar mientras hay un visor conectado.
window-snd-volume-headset = Se cambia con los botones del visor.
window-snd-mic = Micrófono del visor en el PC
window-snd-mic-desc = Los programas del PC lo ven como el micrófono "Prostir".
window-snd-mic-ready = El micrófono "Prostir" está listo
window-snd-mic-off = Desactivado: los programas del PC no ven el micrófono del visor
window-snd-mic-in-headset = Se activa y se desactiva en el visor.
window-snd-mic-waiting = El micrófono aparece cuando un visor se conecta.
window-snd-mic-not-allowed = El visor no ha permitido el micrófono. Permitirlo para Prostir en los ajustes del visor, entre los permisos de las aplicaciones.
window-snd-mic-failed = No se pudo crear el micrófono: { $reason }

## Calidad

window-q-title = Calidad
window-q-sub = Cómo se codifican los monitores para el visor.
window-q-bitrate = Tasa de bits
window-q-bitrate-desc = { $n } Mbit/s por monitor ahora. Más es más nítido y necesita una red más rápida.
window-q-bitrate-desc-large = { $n } Mbit/s por monitor ahora, { $large } para monitores de 2560x1440 o más por USB. Más es más nítido y necesita una red más rápida.
window-q-mbit = { $n }
window-q-sharp = Texto más nítido
window-q-sharp-desc = Un ajuste del codificador más lento que mantiene más claro el texto pequeño.
window-q-sharp-desc-by-size = Un ajuste del codificador más lento que mantiene más claro el texto pequeño. Activado por defecto en cada monitor; el que no se pueda codificar a tiempo con él usa el ajuste más rápido.
window-q-sharp-slowed = El PC no pudo codificar algunos monitores a tiempo con texto más nítido, así que usan el ajuste más rápido.
window-q-codec = Códec
window-q-codec-desc = HEVC si el PC y el visor pueden; si no, H.264.
window-q-cpu = Codificar en el procesador
window-q-cpu-desc = Incluso donde la tarjeta gráfica podría.
window-q-using-gpu = Ahora: { $codec } en la tarjeta gráfica
window-q-using-cpu = Ahora: { $codec } en el procesador
window-q-using-none = Empieza con los monitores.

## Aspecto

window-look-title = Aspecto
window-look-sub = Tema, paleta e idioma de esta ventana.
window-look-theme = Tema
window-look-system = Como el sistema
window-look-light = Claro
window-look-dark = Oscuro
window-look-now-light = El sistema es claro ahora.
window-look-now-dark = El sistema es oscuro ahora.
window-look-now-none = El sistema no indica cuál prefiere: se muestra el oscuro.
window-look-palette = Paleta
window-look-palette-ink = Prostir
window-look-palette-graphite = Neutra
window-look-palette-desc = Prostir tiene un toque de azul. Neutra es solo gris, para que nada tiña los monitores.
window-look-lang = Idioma
window-look-lang-more = Más idiomas: poner un archivo .ftl en { $dir }
window-look-lang-credit = Traducción: { $names }
window-look-local = Prostir no está en ejecución: la elección se mantiene mientras esta ventana esté abierta.
window-look-file = Archivo de tema
window-look-file-ok = En uso. Los cambios del archivo se ven al instante, sin reiniciar.
window-look-file-none = No hay archivo: se usa el tema integrado. Crear uno para cambiar colores o tamaños.
window-look-file-issues = Estos valores no se leyeron; se usan los integrados en su lugar:
window-look-file-contrast = Contraste insuficiente (texto y bordes de los controles):
window-look-create = Crear el archivo
window-look-open = Abrir la carpeta
window-issue-not-toml = El archivo no se lee como TOML: { $why }
window-issue-format = format = { $value }: esta ventana solo lee el formato 1, así que no se usa nada del archivo.
window-issue-bad = { $at } = { $value } no es válido aquí
window-issue-unknown = { $at } no es una clave conocida
window-issue-font = { $at }: no se puede leer la fuente ({ $why })
window-issue-unreadable = No se puede leer el archivo: { $why }
window-contrast-line = { $scheme }: { $fg } sobre { $bg } es { $ratio }:1, necesita { $need }:1
window-scheme-light = Claro
window-scheme-dark = Oscuro

## Primer uso

window-fr-title = Primeros pasos
window-fr-step = Paso { $n } de { $total }
window-fr-back = Atrás
window-fr-next = Siguiente
window-fr-done = Listo
window-fr-1-title = Instalar Prostir en el visor
window-fr-1-body = Activar el modo desarrollador en el visor, conectarlo con un cable USB e instalar prostir.apk de la misma versión que Prostir en este PC.
window-fr-1-link = Abrir la página de versiones
window-fr-2-title = Abrir Prostir en el visor cerca de este PC
window-fr-2-body = El visor y el PC deben estar en la misma red Wi-Fi. El visor encuentra este PC por sí solo.
window-fr-2-looking = Buscando el visor en la red
window-fr-2-found = { $name } ve este PC
window-fr-2-closed = El emparejamiento está cerrado, así que un visor nuevo no puede encontrar este PC.
window-fr-2-asks = El visor pide un código en cuanto encuentra este PC.
window-fr-3-title = Emparejar con un código
window-fr-3-body = El código se necesita una vez: después, este visor se conecta solo.
window-fr-3-wait = Cuando el visor pida un código, el PC lo muestra aquí.
window-fr-4-title = ¿Iniciar Prostir con el sistema?
window-fr-4-body = Así el visor encuentra el PC justo después de iniciar sesión. Sin ventanas ni trabajo extra: mientras no hay visor, Prostir solo espera.

## Mensajes tras una acción

window-notice-failed = No funcionó: { $why }
window-notice-timeout = Prostir no respondió a tiempo. Intentar de nuevo.
window-notice-not-running = Prostir no está en ejecución, así que el cambio no se guardó.
window-notice-broken = Prostir respondió algo que esta ventana no entiende: { $why }
window-notice-close = Cerrar el mensaje

### Headset app

## Palabras usadas en muchos sitios

headset-off = Desactivado
headset-on = Activado
headset-show = Mostrar
headset-hide = Ocultar
headset-cancel = Cancelar
headset-connect = Conectar
headset-menu = Menú
headset-focus = Enfoque
headset-cinema = Cine
headset-line-up = Alinear
# $value (Number): a percentage, 40 to 100
headset-percent = { $value } %

## El encabezado y las pestañas

headset-status-update-needed = Actualización necesaria
headset-status-pairing = Emparejando…
# $pc (String): the PC's name
headset-status-connected = Conectado a { $pc }
headset-status-searching = Buscando un PC…
headset-change-pc = Cambiar de PC
headset-tab-quick = Rápido
headset-tab-monitors = Monitores
headset-tab-profiles = Perfiles
headset-tab-settings = Ajustes

## El menú de la palma

headset-wrist-in-front = Delante
headset-wrist-mouse = ¿Ratón?
headset-wrist-screenshot = Captura
# $percent (Number): the headset's battery, 0 to 100
headset-battery-level = { $percent } %
# $percent (Number): the headset's battery, 0 to 100
headset-battery-charging = { $percent } % · cargando

## Antes de un PC: la bienvenida y los PC encontrados

headset-welcome-title = Prostir muestra los monitores del PC
# $site (String): Prostir's site, where the PCs it runs on are listed
headset-welcome-pc-app = Qué PC son compatibles: { $site }
headset-welcome-install = Instalar Prostir en el PC
headset-welcome-start = Iniciarlo
headset-welcome-start-note = El icono de Prostir aparece en la bandeja.
headset-welcome-finds = El visor encuentra el PC
headset-welcome-finds-wifi = En la misma red Wi-Fi.
headset-welcome-finds-wifi-usb = En la misma red Wi-Fi, o por cable USB.
headset-connect-searching = Buscando PC en la red…
headset-connect-found = Encontrado
headset-found-cable = cable
headset-connect-blocked = está en la red, pero la conexión está bloqueada.
headset-connect-allow-port = Permitir el puerto TCP 47830 en el cortafuegos del PC.
headset-connect-type-ip = Escribir una dirección IP
headset-connect-new-title = No se encontró ningún PC con Prostir
headset-connect-new-pair = En el PC, abrir el menú de Prostir y elegir "Emparejar un visor nuevo".
headset-connect-or-type = O escribir la dirección del PC: la ventana de Prostir en el PC la muestra.
headset-connect-or-usb = O conectar el visor al PC con un cable USB.
headset-connect-silent-title = El PC no responde
headset-connect-silent-check = Comprobar que Prostir se ejecuta en el PC y que el PC está en la misma red.
# Shown after a PC's name in the list of PCs found
headset-connect-pairing-open = emparejamiento abierto
headset-key-delete = Borrar
headset-key-done = Listo

## Emparejamiento

# $pc (String): the PC's name
headset-pairing-with = Emparejando con { $pc }
headset-pairing-failed = El código no coincide. Intentar de nuevo
headset-pairing-busy = Otro visor se está emparejando con este PC. Se volverá a intentar en un momento.
headset-pairing-type-on-pc = Escribir este código en la ventana de Prostir del PC:
headset-pairing-once = Solo se necesita una vez por PC.
headset-pairing-other-way-type-here = La otra forma: código en el PC, escribirlo aquí
headset-pairing-type-pc-code = Escribir el código que muestra el PC
headset-pairing-where-pc-code = (una notificación o el icono de Prostir en la bandeja):
headset-pairing-other-way-type-on-pc = La otra forma: código en el visor, escribirlo en el PC
headset-offer-new = Un PC nuevo
headset-offer-wrong-codes = El código no coincidió varias veces
headset-offer-forgotten = El PC ya no conoce este visor
headset-offer-pc-refused = El emparejamiento no se inició en el PC
headset-offer-own-pc = Emparejar el visor solo con un PC propio.
headset-offer-code = Se escribirá un código de un dispositivo en el otro.
headset-offer-pair = Emparejar
headset-offer-try-again = Reintentar
headset-offer-pair-again = Emparejar de nuevo
headset-offer-not-now = Ahora no

## Versiones que no pueden conectarse

headset-update-headset = Actualizar la aplicación en el visor
headset-update-pc = Actualizar Prostir en el PC
# $pc (String): the PC app's version; $headset (String): this app's version
headset-update-versions = El PC tiene { $pc }, el visor tiene { $headset }.
headset-update-versions-differ = Las versiones distintas no pueden conectarse.
headset-update-pc-from = Descargar la nueva versión para PC desde
headset-update-connects-by-itself = El visor se conecta solo cuando las versiones coinciden.
headset-store-update-library = Actualizar Prostir en la biblioteca del visor:
headset-store-update-apk = Instalar el APK nuevo desde
# $store (String): the name of the store this build comes from
headset-store-not-confirmed = No se pudo confirmar que Prostir viene de { $store }

## Los consejos del primer uso

headset-intro-title = Los monitores ya están aquí. Algunos consejos:
headset-intro-menu = Menú
headset-intro-menu-text = El botón redondo bajo el monitor principal, o el botón de menú o X del mando izquierdo.
headset-intro-move = Mover un monitor
headset-intro-move-text = Mantener el botón de agarre y apuntar. Con las manos: pellizcar y mantener medio segundo.
headset-intro-line-up = Alinear
headset-intro-line-up-text = El botón A cierra las juntas entre monitores. Uno soltado junto a otro se pega a él.
headset-intro-finger = Con un dedo
headset-intro-finger-text = Con las manos a la vista, basta tocar el menú como una tableta.
headset-intro-off = Visor quitado
headset-intro-off-text = Tras 10 s, las ventanas, el sonido y el micrófono vuelven al PC.
headset-intro-done = Entendido

## Rápido

headset-profiles = Perfiles
headset-profile-n = Perfil { $n }
headset-profiles-all = Todos los perfiles
headset-profiles-none-short = Aún no hay perfiles
headset-layout-lying = Acostado
headset-quick-in-front = Delante de mí
headset-quick-in-front-state = Girar todo hacia mí
headset-keyboard-window = Ventana del teclado
headset-pc-sound = Sonido del PC
headset-sound-in-headset = En el visor
headset-sound-on-pc = En el PC
headset-microphone = Micrófono
headset-quick-mic-headset = El del visor
headset-quick-mic-pc = El del PC
headset-quick-detach = Separar ventana
headset-quick-detach-full = Ya hay tres: cerrar una
headset-quick-detach-state = La ventana activa del PC, aparte
headset-quick-window-here = Ventana aquí
headset-quick-window-here-state = Al monitor de delante
headset-quick-screenshot = Captura
headset-quick-screenshot-state = Del monitor de delante

## Monitores

# $n (String): the monitor's number, as the PC's display settings show it
headset-monitor-n = Monitor { $n }
# $n (Number): the window panel's number, from 1
headset-window-n = Ventana { $n }
headset-place-left = izquierda
headset-place-middle = centro
headset-place-right = derecha
headset-place-above = arriba
headset-place-below = abajo
headset-monitor-remove-confirm = ¿Quitar? Pulsar de nuevo
headset-monitor-primary = Principal
headset-monitor-make-primary = Hacer principal
headset-pc-display = Pantalla del PC
# $name (String): the PC's name for its display (HDMI-A-1)
headset-pc-display-named = Pantalla { $name }
headset-laptop-screen = Pantalla del portátil
headset-pc-display-not-connected = no conectada
headset-pc-display-shown = Visible
headset-pc-display-hidden = Oculta
headset-pc-displays = Pantallas del PC
headset-pc-display-limit = límite del PC alcanzado
headset-pc-input-off = El control del ratón está desactivado en el PC. Activarlo en la ventana de Prostir del PC, en Visores.
# $page (Number): the page shown; $pages (Number): how many pages there are
headset-page-of = Página { $page } de { $pages }
headset-scale = Escala
headset-scale-auto = Auto
headset-monitors-line-up = Alinear: cerrar las juntas (botón A)
headset-add-monitor = Añadir monitor
# $count (Number): how many monitors the PC makes at most
headset-monitors-at-most =
    { $count ->
        [one] Máximo { $count } monitor
       *[other] Máximo { $count } monitores
    }
headset-layout = Distribución
headset-layout-reset = Restablecer
headset-layout-reset-confirm = ¿Restablecer? Pulsar de nuevo
headset-layout-around = A mi alrededor
headset-layout-wall = Pared
headset-curve = Curvatura
headset-curve-flat = Plana
headset-curve-gentle = Suave
headset-curve-strong = Fuerte
headset-follow-head = Seguir mi cabeza
headset-magnet = Pegarse entre sí
headset-drag = Arrastrar
headset-drag-one = Un monitor
headset-drag-row = Fila
headset-drag-all = Todos juntos
headset-drag-locked = Bloqueado
headset-cinema-screen = Pantalla de cine
headset-profile-replace = ¿Reemplazar?

## Perfiles

headset-profile-new = Perfil nuevo
headset-profile-save-here = Guardar aquí
headset-profile-delete-confirm = Pulsar de nuevo para borrar
headset-profiles-none = Disponer los monitores y pulsar "Perfil nuevo": la disposición se guarda, a una pulsación de distancia.
# $count (Number): how many profiles there can be
headset-profiles-at-most =
    { $count ->
        [one] Máximo { $count } perfil
       *[other] Máximo { $count } perfiles
    }
headset-profiles-rename-hint = El nombre de un perfil se puede cambiar en la ventana de Prostir del PC.
# $name (String): the profile, as the menu named it ("Profile 2")
headset-note-profile-deleted = Perfil "{ $name }" borrado
# $count (Number): how many profiles there can be
headset-note-profiles-full =
    { $count ->
        [one] Ya hay { $count } perfil: borrar uno primero
       *[other] Ya hay { $count } perfiles: borrar uno primero
    }

## Ajustes

headset-section-look = Aspecto
headset-section-controls = Controles
headset-section-sound = Sonido
headset-section-language = Idioma
headset-section-pc = PC
headset-section-paired = PC emparejados
headset-section-help = Ayuda

## Ajustes: aspecto

headset-background = Fondo
headset-background-black = Negro
headset-background-room = Habitación
headset-background-dimmed = Atenuado
headset-background-own = Foto propia
headset-background-own-where = Foto propia: una imagen de 360° guardada como
headset-sky-night = Noche
headset-sky-sunset = Atardecer
headset-sky-space = Espacio
headset-sky-aurora = Aurora
headset-focus-dim-others = Atenuar los demás
headset-focus-note = Los monitores sin el ratón se oscurecen.
headset-keyboard-window-note = Muestra el escritorio real. Colocarla sobre el teclado.
headset-keyboard-window-note-tracked = Muestra el escritorio real. Se mueve con el teclado mientras el visor lo ve.
headset-keyboard-window-follows = Está sobre el teclado y se mueve con él.
headset-rest = Recordatorios de descanso
headset-rest-every-20 = Cada 20 min
headset-rest-hourly = Cada hora
headset-brightness = Brillo de los monitores

## Ajustes: controles

headset-hands = Manos
headset-hands-use = Mostrar y usar
headset-gaze-mouse = El ratón sigue la mirada
headset-gaze-mouse-note = Al mirar otro monitor, el ratón se mueve allí.
headset-gaze-mouse-unavailable = Este PC no permite mover el ratón.
headset-menu-size = Tamaño del menú
headset-menu-size-normal = Normal
headset-menu-size-large = Grande
headset-palm-menu = Menú de la palma
headset-palm-menu-left = Mano izquierda
headset-palm-menu-right = Mano derecha
headset-display-rate = Frecuencia de pantalla del visor
headset-display-rate-normal = { $hz } Hz
headset-display-rate-saver = { $hz } Hz, más autonomía
headset-display-rate-note = El vídeo va a 60 fotogramas por segundo, así que { $hz } Hz lo conserva entero.
headset-display-rate-now = La pantalla muestra ahora { $hz } Hz.
headset-menu-button = Botón redondo del menú junto al monitor

## Ajustes: sonido

headset-sound-plays = El sonido del PC suena
headset-sound-apps-hear = Las apps del PC oyen
headset-sound-mic-headset = El micrófono del visor
headset-sound-mic-pc = El micrófono del PC
headset-sound-mic-denied-1 = Prostir no puede usar el micrófono. Permitirlo en los
headset-sound-mic-denied-2 = ajustes del visor (permisos de las aplicaciones).
headset-sound-ask-again = Preguntar de nuevo
headset-sound-from-screen = Sonido desde la pantalla
headset-sound-from-screen-note = El sonido sale del monitor con la ventana que lo reproduce.
headset-sound-about-1 = Mientras el visor está conectado, el sonido del PC suena en él
headset-sound-about-2 = y las apps del PC oyen el micrófono del visor.
headset-sound-about-3 = El micrófono se activa solo mientras una app graba.
headset-sound-about-4 = Al quitarse el visor, ambos vuelven al PC.

## Ajustes: idioma, hora y fecha

headset-language-title = Idioma del menú · Language
headset-language-like-pc = Igual que el PC
headset-language-like-system = Igual que el sistema
headset-language-more = Más…
# $language (String): the language's code (de, pt-BR)
headset-language-problems = Algunas líneas del archivo del idioma { $language } no se pudieron leer: se muestran en inglés
# $language (String): the language's code (de, pt-BR)
headset-language-missing = No hay archivo para el idioma { $language }: el menú sigue en inglés
headset-time = Hora
headset-date = Fecha
headset-date-like-menu = Como el menú

## Ajustes: el PC

headset-pc-not-connected = Disponible mientras hay un PC conectado.
headset-pc-quality = Calidad de vídeo
headset-pc-quality-economy = Económica
headset-pc-quality-normal = Normal
headset-pc-quality-high = Alta
headset-pc-encoding-on = Codificar en
headset-pc-gpu = Tarjeta gráfica
headset-pc-cpu = Procesador
headset-pc-codec = Códec
headset-pc-codec-note = HEVC: el texto más nítido. H.264: menos memoria en el PC.
headset-pc-sharp = Texto más nítido (+2 ms)
headset-pc-notifications = Notificaciones del PC en el visor
headset-no-limits = Sin límites
headset-no-limits-note = Más monitores y pantallas de los que Prostir aconseja. Pueden saltarse fotogramas, y el visor puede calentarse y gastar la batería más rápido.
headset-streams-at-most = { $count ->
    [one] Este visor muestra como máximo { $count } pantalla a la vez
   *[other] Este visor muestra como máximo { $count } pantallas a la vez
}
headset-add-limit-together = { $count ->
    [one] Hasta { $count } monitor o pantalla del PC
   *[other] Hasta { $count } monitores y pantallas del PC
}
headset-paired-pcs = PC emparejados
headset-paired-none = Ninguno
headset-paired-forget-confirm = ¿Olvidar? De nuevo
headset-paired-forget = Olvidar
# $count (Number): how many more paired PCs there are
headset-paired-more = Y { $count } más

## Ajustes: ayuda

headset-hint-finger = Dedo: tocar un botón, o arrastrar el menú por un punto vacío
headset-hint-hand = Mano desde lejos: pellizcar para pulsar, pellizcar y mantener para mover
headset-hint-rest = Palma hacia abajo: la mano descansa y no apunta. Palma de lado: la mano apunta.
headset-hint-controller = Mando: el gatillo pulsa, el agarre mueve
headset-hint-stick = Palanca mientras se sujeta: distancia y tamaño. A: alinear
headset-help-show-tips = Mostrar los consejos de nuevo
headset-help-translators = Traducción: { $names }

## Alrededor de los monitores

headset-attach = Fijar
headset-adding-monitor = Añadiendo un monitor…

## Mensajes

headset-ask-waiting = Un momento…
headset-rest-eyes = Descansar la vista: mirar a lo lejos durante 20 segundos
headset-rest-hour = Una hora en el visor: es momento de un breve descanso
# $path (String): where the PC saved the picture
headset-toast-screenshot-saved = Captura guardada: { $path }
# $name (String): the profile, as the menu names it ("Profile 2")
headset-toast-profile-saved = Guardado en "{ $name }"
# $name (String): the profile, as the menu names it ("Profile 2")
headset-toast-profile-switched = Cambiado a "{ $name }"
# $error (String): what went wrong, as the system says it
headset-error-send = No se pudo enviar al PC: { $error }
headset-error-not-connected = Sin conexión con un PC
# $name (String): the display's name; $size (String): its size, 5120×1440;
# $codec (String): H264 or H265
headset-error-too-big = { $name }: { $size } ({ $codec }) es demasiado grande para que este visor lo muestre
# $error (String): what went wrong, as the system says it
headset-error-cameras = Cámaras no disponibles: { $error }
headset-error-cameras-lost = Las cámaras dejaron de funcionar: "Habitación" y "Atenuado" vuelven cuando la aplicación se inicie de nuevo.
headset-error-keyboard-window = La ventana del teclado no se puede mostrar ahora: se vuelve a intentar en el próximo inicio de la aplicación.
# $count (Number): how many monitors are hidden, 1 or more
headset-layers-hidden = { $count ->
    [one] Demasiado para mostrar a la vez: el monitor más lejano se oculta por ahora
   *[other] Demasiado para mostrar a la vez: los { $count } monitores más lejanos se ocultan por ahora
}
## La imagen de un monitor, bajo su nombre en el menú
headset-video-trouble = Sin imagen, recuperando…
headset-display-paused = En pausa
headset-picture-no-room = Ahora no cabe
headset-display-paused-locked = En pausa: la pantalla del PC está bloqueada
headset-display-paused-secure = En pausa: el PC pide permiso en su propia pantalla
# $codec (String): the video's codec, H.264 or H.265
headset-video-no-decoder = este visor no tiene decodificador { $codec }
# $codec (String): H.264 or H.265; $size (String): the picture's size, 7680 × 2160
headset-video-bad-size = este visor no decodifica { $codec } a { $size }
headset-video-no-surface = el visor no pudo mostrar esta imagen
headset-video-stopped = el decodificador de vídeo se detuvo
headset-video-undecodable = el visor no pudo decodificar esta imagen
# $reason (String): why, one of the lines above
headset-video-not-shown = No se muestra: { $reason }
# $name (String): the monitor, as the menu names it ("Monitor 2"); $reason (String): why, one of the lines above
headset-video-failed = { $name } no se muestra: { $reason }
# $typed (String): what was typed
headset-error-not-ip = «{ $typed }» no es una dirección IP
# $error (String): what went wrong, as the system says it
headset-error-save-settings = No se pudieron guardar los ajustes: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-desk = No se pudo guardar la disposición: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-profiles = No se pudieron guardar los perfiles: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-keyboard = No se pudo guardar dónde está la ventana del teclado: { $error }
# $error (String): what went wrong, as the system says it
headset-error-save-files = No se pudieron guardar los cambios: { $error }
# Said after "Could not save ...: " when the file is left as it is (made by a newer version of the app, or unreadable)
headset-save-left = el archivo es de otra versión o no se puede leer, se deja como está
headset-pc-usb = PC (USB)
headset-bye-pc-quit = Se cerró la aplicación del PC
headset-bye-forgotten = El PC ya no conoce este visor. Volver a emparejarlos
headset-bye-pc-ended = El PC terminó la conexión
headset-bye-stopped-on-pc = Se detuvo la pantalla compartida en el PC
headset-bye-silence = Sin conexión con el PC

## Bajo el botón pulsado en el menú

headset-note-monitor-added = Monitor añadido
headset-note-monitor-removed = Monitor quitado
headset-note-window-closed = La ventana volvió a los monitores
headset-note-primary = Ahora es el monitor principal
headset-note-display-shown = La pantalla del PC se muestra
headset-note-display-hidden = La pantalla del PC está oculta
headset-note-scale = Escala cambiada
headset-note-scale-auto = La escala sigue el tamaño del monitor
headset-note-no-limits-on = Se permiten más monitores y pantallas
headset-note-no-limits-off = Límites recomendados de nuevo
headset-note-sound-headset = El sonido del PC suena en el visor
headset-note-sound-pc = El sonido del PC suena en el PC
headset-note-encoding = Ajustes de vídeo aplicados
headset-note-window-detached = Ventana separada
headset-note-window-here = Ventana movida aquí
headset-note-layout = Monitores redistribuidos
headset-note-lined-up = Juntas cerradas
headset-note-in-front = Todo está delante
headset-note-reset = Los monitores están como los coloca la distribución
headset-note-locked = La disposición está bloqueada. Para mover monitores, en el menú: Arrastrar, Un monitor
headset-note-keyboard-untracked = El visor no sigue el teclado: la ventana se queda donde se colocó.
headset-note-mic-headset = Las apps del PC oyen el micrófono del visor
headset-note-mic-pc = Las apps del PC oyen el micrófono del PC
headset-note-mic-ask = El sistema pedirá acceso al micrófono
headset-note-mic-allowed = Acceso al micrófono permitido
headset-note-mic-denied = Sin acceso al micrófono
headset-note-language = Idioma del menú cambiado
# $pc (String): the PC's name
headset-note-pc-forgotten = { $pc } eliminado de los PC emparejados
# $pc (String): the PC's name
headset-note-paired = Emparejado con { $pc }
headset-note-no-monitor-in-front = No hay ningún monitor delante

## Lo que respondió el PC cuando una petición falló

headset-failure-not-connected = Sin conexión con el PC
headset-failure-disconnected = Se perdió la conexión con el PC
headset-failure-timed-out = El PC no responde
headset-failure-unsupported = El PC no puede hacer esto
headset-failure-not-allowed = No permitido para este visor
headset-failure-unknown-display = Esa pantalla ya no existe
headset-failure-limit = Se alcanzó el límite
headset-failure-bad-size = Un tamaño que el PC no crea o que el visor no puede mostrar
headset-failure-last-display = El último monitor se queda
headset-failure-no-window = No hay ninguna ventana activa en el PC
headset-failure-desktop = El escritorio del PC no lo hizo
headset-failure-encoder = El codificador del PC no arrancó
headset-failure-capture = No se pudo tomar la imagen
headset-failure-sound = No se pudo cambiar el sonido
headset-failure-not-on-displays = El ratón no está en los monitores
headset-failure-no-such-profile = No existe ese perfil
headset-failure-bad-argument = Un valor fuera de rango
headset-failure-other = No funcionó

## La fecha del menú de la palma y el reloj de 12 horas

# $weekday (String): weekday-0 to weekday-6; $day (Number): the day of the month;
# $month (String): month-0 to month-11
headset-date-format = { $weekday }, { $day } { $month }
headset-weekday-0 = dom
headset-weekday-1 = lun
headset-weekday-2 = mar
headset-weekday-3 = mié
headset-weekday-4 = jue
headset-weekday-5 = vie
headset-weekday-6 = sáb
headset-month-0 = ene
headset-month-1 = feb
headset-month-2 = mar
headset-month-3 = abr
headset-month-4 = may
headset-month-5 = jun
headset-month-6 = jul
headset-month-7 = ago
headset-month-8 = sep
headset-month-9 = oct
headset-month-10 = nov
headset-month-11 = dic
# $time (String): 2:05; $half: am or pm
headset-time-12h =
    { $half ->
        [am] { $time } a. m.
       *[pm] { $time } p. m.
    }
