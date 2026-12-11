# Тексти Prostir українською: один файл для програми на ПК, вікна налаштувань і
# програми в шоломі. Чого тут бракує, береться з en.ftl.

language-name = Українська

### PC app

## Тексти з числом: слово стоїть у формі, якої потребує число

pc-limit-monitors = Щонайбільше { $n } { $n ->
    [one] монітор
    [few] монітори
   *[many] моніторів
}
pc-limit-windows = Щонайбільше { $n } { $n ->
    [one] вікно
    [few] вікна
   *[many] вікон
}
pc-limit-physical = Щонайбільше { $n } { $n ->
    [one] екран ПК
    [few] екрани ПК
   *[many] екранів ПК
}
pc-quality-custom = Власна: { $n } Мбіт/с
pc-limit-streams = Щонайбільше { $n } { $n ->
    [one] екран
    [few] екрани
   *[many] екранів
} разом

## src/ctl.rs

pc-ctl-waiting-for-the-headset-asleep = Чекає на шолом (спить)
# $port (Number): the port Prostir listens on
pc-ctl-port-taken = Не працює: порт { $port } зайнятий іншою програмою
pc-ctl-not-running = Не працює
# $why: what the system said
pc-ctl-no-session-bus = Немає сеансової шини: { $why }
pc-ctl-prostir-is-not-running = Prostir не працює
pc-ctl-no-answer-in-time = Немає відповіді вчасно
# $path: the file the picture is in
pc-ctl-saved-whole = Збережено: { $path } (уся стільниця)
pc-ctl-saved = Збережено: { $path }
# $id (Number): the new monitor's id
pc-ctl-added-id = Додано, номер { $id }
# $n (Number): seconds left
pc-ctl-pairing-is-open-for = Сполучення відкрите ще { $n } с
pc-ctl-done = Зроблено
pc-ctl-yes = так
pc-ctl-no = ні
pc-ctl-not-asked-yet = ще не спитано
pc-ctl-unknown = невідомо
pc-ctl-not-available = недоступно
pc-ctl-on = увімкнено
pc-ctl-off = вимкнено
# $name: the headset's name, $via: USB or Wi-Fi, $n (Number): its virtual monitors
pc-ctl-connected = Підключено: { $name } ({ $via }), моніторів: { $n }
pc-ctl-connected-taken-off = Підключено: { $name } ({ $via }, знято), моніторів: { $n }
# $n (Number): the virtual monitors kept
pc-ctl-waiting-for-the-headset-monitors = Чекає на шолом, монітори лишаються: { $n }
pc-ctl-waiting-for-a-headset = Чекає на шолом
# $interface: the network interface, like wlp3s0
pc-ctl-power-saving-is-on-for-this = На Wi-Fi цього ПК ({ $interface }) увімкнено енергозбереження: воно може затримувати картинку на десятки мс. Допоможе кабель або `nmcli connection modify <з'єднання> 802-11-wireless.powersave 2`
pc-ctl-monitor = монітор
pc-ctl-pc-display = екран ПК
pc-ctl-window = вікно
# The state of a display in `monitor list`.
# $state: starting, running, failed, absent, kept, paused or other
# $shown: yes or no for a display of the PC, none for any other
# $primary: yes or no
pc-ctl-display-state = { $state ->
    [starting] запускається
    [running] працює
    [failed] не вдалося
    [absent] не під'єднано
    [kept] чекає на шолом
    [paused] на паузі
   *[other] { "" }
}{ $shown ->
    [yes] , показано
    [no] , приховано
   *[none] { "" }
}{ $primary ->
    [yes] , головний
   *[no] { "" }
}
# What a display's encoder made, in `monitor list`; each a number with one decimal.
# $fps: frames a second, $repeats: of them repeated, $mbit: the bitrate, $encode: the time to encode a frame, $max: the longest
pc-ctl-stats = { $fps } кадрів/с ({ $repeats } повторених), { $mbit } Мбіт/с, кодування { $encode } мс (макс. { $max })
# A headset in `headsets`.
# $role: guest or main, $input: yes or no (the mouse and keyboard are allowed), $connected: yes or no
pc-ctl-headset-state = { $role ->
    [guest] гість
   *[main] головний
}{ $input ->
    [yes] , миша й клавіатура
   *[no] { "" }
}{ $connected ->
    [yes] , підключено
   *[no] { "" }
}
pc-ctl-prostir-is-not-running-waiting = Prostir не працює, чекаю
pc-ctl-prostir-is-running = Prostir працює
# $name: the headset's name, $headset: its key, $via: how it connected
pc-ctl-headset-connected = Шолом підключився: { $name } ({ $headset }, { $via })
# $headset: its key, $reason: why it left
pc-ctl-headset-disconnected = Шолом відключився: { $headset } ({ $reason })
pc-ctl-headset-put-on = Шолом вдягнули: { $headset }
pc-ctl-headset-taken-off = Шолом зняли: { $headset }
pc-ctl-prostir-did-not-come-on-the = Prostir не з'явився на шині вчасно
# $how: how it ended, like exit status: 1
pc-ctl-prostir-ended-before-it-started = Prostir завершився, не запустившись ({ $how })
# A mistake in the words after `prostir ctl`.
# $what: what was expected, one of the keys below
# $given: yes when $word, what came instead (in quotes), is said, else no
pc-ctl-error-expected = Очікується { $what ->
    [on-off] on або off
    [preset] номер пресета
    [preset-range] номер пресета від 0 до 255
    [display] номер екрана
    [mbit] швидкість у Мбіт/с
    [metres] число метрів
    [monitor] номер монітора
    [yaw] кут убік у градусах
    [pitch] кут угору у градусах
    [distance] відстань у метрах
    [width] ширина в метрах
    [pc] номер ПК
    [range-of-pc] номер ПК від 0 до 255
    [seen] номер розстановки
    [profile] назва профілю або його номер, як у меню шолома
    [profile-rename] номер або назва профілю, потім його нова назва
    [curve] curve flat, gentle або strong
    [monitor-size] WxH
    [monitor-size-scale] WxH, WxH@1.25 або WxH@125%
    [monitor-command] monitor list, add WxH, remove ID, retry ID або primary ID
    [screen] screen show ID або screen hide ID
    [codec] codec h264, hevc або auto
    [sound] sound headset або sound pc
    [forget] шолом (його ключ або назва) чи --all
    [input] input on|off HEADSET (його ключ або назва)
    [count] yes, no, unasked або status
   *[place] YAW PITCH, distance METRES або width METRES
}{ $given ->
    [yes] , а не { $word }
   *[no] { "" }
}
# $word: what came, in quotes
pc-ctl-error-unexpected = Несподіване { $word }
pc-ctl-error-no-command = Немає команди { $word }
pc-ctl-error-twice = { $word } указано двічі
pc-ctl-error-flags = --cpu працює лише з codec, --all лише з forget
# The help of `prostir ctl`: what each command does, beside the command, which stays as it is.
pc-ctl-help-status = що зараз робить Prostir
pc-ctl-help-watch = що відбувається, по рядку на подію, до Ctrl+C
pc-ctl-help-profile = профіль шолома: його номер, як у меню шолома, або назва
pc-ctl-help-profile-rename = дає профілю N (його номер або назва з одного слова) назву NEW NAME; без неї повертає номер
pc-ctl-help-curve = вигин моніторів у шоломі
pc-ctl-help-distance = відстань до всієї розстановки
pc-ctl-help-place = ставить монітор ID у шоломі: його центр на YAW градусів убік (праворуч більше за 0) і на PITCH градусів угору, його відстань і ширина в метрах; pc N: монітор іншого ПК, як його нумерує `ctl status --json`; seen N: номер розстановки, за якою зроблено запит (за замовчуванням найновіша)
pc-ctl-help-screenshot = знімок монітора: де його збережено
pc-ctl-help-input = миша й клавіатура з цього шолома (його ключ або назва): дозволено чи ні
pc-ctl-help-count = рахувати цей ПК серед користувачів (unasked: спитати знову)
pc-ctl-help-exit-codes = Коди виходу: 0 зроблено, 1 не вдалося, 2 Prostir не працює або шолом не підключено, 3 немає відповіді вчасно, 64 неправильні аргументи.

## src/cli.rs

# `prostir --help`
pc-cli-about = Віртуальні монітори для KDE Plasma і Hyprland, що транслюються на Meta Quest 3
pc-cli-about-long =
    Віртуальні монітори для KDE Plasma і Hyprland, що транслюються на Meta Quest 3.

    Без команди: відкриває вікно налаштувань, за потреби запускаючи Prostir у фоні.
pc-cli-serve = Працювати у фоні: чекати на шолом і обслуговувати його (так запускають автозапуск і systemd).
pc-cli-ctl = Спитати щось у запущеного Prostir (`prostir ctl help` показує команди).
pc-cli-mcp = Те саме через Model Context Protocol на stdin і stdout, для агента (`claude mcp add prostir -- prostir mcp`).

## src/platform/mod.rs

# A monitor given as `-m 2560x1440` or `-m 3840x2160@1.5`
pc-spec-expected = Очікується ШИРИНАxВИСОТА, наприклад 2560x1440, або ШИРИНАxВИСОТА@МАСШТАБ, наприклад 3840x2160@1.5
pc-spec-bad-width = Ширина не є числом: { $word }
pc-spec-bad-height = Висота не є числом: { $word }
pc-spec-bad-scale = Масштаб не є числом: { $word }
# $w, $h (Number): the size in pixels, $scale (Number): the scale, 1 for 100%
pc-spec-out-of-range = Монітор { $w }x{ $h }@{ $scale } поза допустимими межами

## src/control.rs

pc-control-no-headset-is-connected = Шолом не підключено
pc-control-headsets-forgotten-not-saved-title = Сполучені шоломи не збережено
pc-control-headsets-forgotten-not-saved = Сполучені шоломи забуто, але це ще не збережено: Prostir пробує знову, і доки не вдасться, після перезапуску їм знову довірятимуть. Перевірте, чи є місце на диску і чи можна писати в теку налаштувань

## src/main.rs

pc-main-prostir-in-the-hyprland-config = Prostir у конфігу Hyprland
pc-main-change-exec-once-prostir-to-exec = Замініть exec-once = prostir на exec-once = prostir serve: сам prostir тепер відкриває вікно налаштувань.
pc-main-prostir-is-not-running = Prostir не працює
# $port (Number): the port Prostir listens on
pc-main-port-taken = Порт { $port } зайнятий іншою програмою.
# $why: what the window said
pc-main-window-failed = Вікно налаштувань зупинилося: { $why }
pc-main-a-monitor-or-encoder-stopped = На ПК зупинився віртуальний монітор або кодувальник
pc-main-headsets-not-saved-at-quit = Prostir завершив роботу, не зберігши зміну в сполучених шоломах, тож після перезапуску забутому шолому можуть знову довіряти або шолом знову зможе керувати мишею й клавіатурою. Перевірте шоломи у розділі «Шоломи» вікна Prostir після наступного запуску

## src/platform/linux/tray.rs

pc-tray-headset-taken-off-streaming-paused = Шолом знято, трансляцію призупинено
# $via: how it is connected, USB or Wi-Fi
pc-tray-headset-connected = Шолом підключено ({ $via })
pc-tray-waiting-for-the-headset = Чекаю на шолом…
pc-tray-no-virtual-monitors = Віртуальних моніторів немає
# $n (Number): how many
pc-tray-virtual-monitors = Віртуальних моніторів: { $n }
pc-tray-virtual-monitors-mirror = Віртуальних моніторів: { $n }, екран ПК у шоломі
# $code: the code to type in the headset
pc-tray-pairing-code = Код сполучення: { $code }
pc-tray-other-headsets = Інших шоломів: { $n }
pc-tray-the-desktop-does-not-respond = Стільниця не відповідає
pc-tray-no-access-to-the-desktop = Немає доступу до стільниці: дивіться вікно налаштувань
pc-tray-headset-microphone-no-permission = Мікрофон шолома: немає дозволу
# $percent (Number): 0 to 100
pc-tray-headset-battery = Заряд шолома: { $percent } %
pc-tray-headset-battery-charging = Заряд шолома: { $percent } %, заряджається
pc-tray-bring-the-monitors-in-front = Монітори перед собою
pc-tray-no-limits = Без обмежень
pc-tray-video-quality = Якість відео
pc-tray-sharper-text-about-2-ms-more = Чіткіший текст (кодування на ~2 мс довше)
pc-tray-count-this-pc-among-users = Рахувати цей ПК серед користувачів
pc-tray-start-with-the-system = Запускати разом із системою
pc-tray-settings = Налаштування…
pc-tray-stop-pairing = Зупинити сполучення
pc-tray-pair-a-new-headset = Сполучити новий шолом
pc-tray-forget-paired-headsets = Забути сполучені шоломи
pc-tray-quit = Вийти
pc-tray-allow-input = Дозволити { $name } керувати мишею й клавіатурою
pc-tray-quality-economy = Економна: 15 Мбіт/с
pc-tray-quality-normal = Звичайна: 30 Мбіт/с
pc-tray-quality-high = Висока: 50 Мбіт/с
pc-tray-quality-usb-large = По USB: { $n } Мбіт/с для моніторів 2560x1440 і більших
# $label: the name of a menu item, $state: `on` or `off`
pc-tray-with-state = { $label }: { $state ->
    [on] увімкнено
   *[off] вимкнено
}

## src/platform/linux/kde/access.rs

pc-kde-needs-wayland = Програмі Prostir потрібна сесія Plasma на Wayland, а ця працює на X11. Вийдіть і на екрані входу оберіть «Plasma (Wayland)».
pc-kde-needs-shortcut-installed = KWin не дає Prostir доступу до екрана, бо жоден ярлик застосунку не вказує на цю програму. Установіть Prostir із пакета (у Nix: nix profile install або додайте до конфігурації системи), щоб ярлик був, потім вийдіть і ввійдіть знову. Якщо вона вже встановлена, вийдіть і ввійдіть знову. Plasma 6.8 чи новішій ярлик не потрібен.
# $exe: the path of the program that runs
pc-kde-needs-shortcut-built = KWin не дає цій копії Prostir доступу до екрана, бо жоден ярлик застосунку не вказує на неї. У теці з вихідним кодом виконайте: scripts/install-kde-shortcut.sh '{ $exe }' і запустіть Prostir знову. Якщо ярлик уже встановлено, вийдіть і ввійдіть знову. Plasma 6.8 чи новішій ярлик не потрібен.
# $version: KWin's version, like 6.5.6
pc-kde-version = (KWin { $version })
pc-kde-sandboxed = KWin { $version } не дає Prostir доступу до екрана, бо програма працює в пісочниці (Flatpak чи Snap). Запустіть Prostir із пакета чи зі збірки, поза пісочницею.
pc-kde-not-offered = KWin не пропонує Prostir свій інтерфейс захоплення екрана. Якщо Plasma щойно оновлювалась, вийдіть і ввійдіть знову.

## src/platform/linux/sway/mod.rs

pc-sway-no-screencopy = Sway не дає Prostir захоплювати свої виходи (wlr-screencopy), тож показати не можна ні віртуальні монітори, ні дисплеї цього ПК.

## src/platform/linux/gnome/mod.rs

pc-gnome-no-windows = У GNOME вікна й фокус потребують розширення GNOME Shell, якого в цій версії Prostir немає.

## src/platform/linux/desktop.rs

# $desktop: the name of the desktop, like Wayfire
pc-desktop-not-supported-yet = Prostir ще не підтримує { $desktop }. Він працює в KDE Plasma, GNOME, Hyprland і Sway.

## src/platform/linux/dialogs.rs

pc-dialogs-a-headset-wants-to-connect-type =
    Шолом хоче підключитися.
    Введіть код, який він показує:
pc-dialogs-code-from-the-headset = { "Код із шолома: " }

## src/platform/linux/autostart.rs

pc-autostart-starting-with-hyprland = Запуск разом із Hyprland
pc-autostart-for-prostir-to-wait-for-the = Щоб Prostir чекав на шолом після входу, додайте в конфіг Hyprland рядок: exec-once = prostir serve
pc-autostart-starting-with-sway = Запуск разом зі Sway
pc-autostart-add-to-the-sway-config = Щоб Prostir чекав на шолом після входу, додайте в конфіг Sway рядок: exec prostir serve

## src/platform/windows/audio.rs

pc-windows-no-sound-to-the-headset-yet = У Windows звук ПК ще не передається на шолом
pc-windows-no-microphone-yet = У Windows мікрофон шолома ще не працює

## src/platform/windows/system.rs

pc-windows-does-not-run-yet = Prostir ще не працює у Windows
pc-windows-no-screenshots-yet = У Windows Prostir ще не робить знімків моніторів

## src/platform/windows/watcher.rs

pc-windows-no-system-holds-the-sockets = У Windows немає системної служби, яка тримала б сокети Prostir
pc-windows-the-watcher-does-not-run-yet = У Windows спостерігач за сокетами Prostir ще не працює

## src/platform/local_api.rs

pc-local-api-prostir-is-quitting = Prostir завершує роботу

## src/local.rs

# $max (Number): the longest name, in bytes
pc-local-a-profile-s-name-is-too = Назва профілю задовга: щонайбільше { $max } { $max ->
    [one] байт
    [few] байти
   *[many] байтів
}
# $why: what the encoder of the command said
pc-local-the-command-does-not-fit = Команда не підходить: { $why }
pc-local-it-did-not-work = Не вдалося
pc-local-no-headset-is-connected = Шолом не підключено
pc-local-commands-from-the-pc-go-to = Команди з ПК виконує лише головний шолом, а підключено гостя
pc-local-the-code-six-digits = Код: шість цифр
pc-local-no-headset-is-waiting-for-a = Жоден шолом не чекає на код
pc-local-a-screenshot-is-taken-while-the = Знімок можна зробити, поки монітори є на стільниці
pc-local-no-picture-while-a-pairing-code-is-good = Знімка не буде, поки чинний код сполучення: на ньому міг би бути код. Спробуйте, коли його використають, або за 5 хвилин
pc-local-the-monitors-left-the-desktop-before = Монітори зникли зі стільниці раніше, ніж знімок
pc-local-quality-5-to-100-mbit-s = Якість: від 5 до 100 Мбіт/с
pc-local-starting-with-the-session-is-not = Тут Prostir не вмикає автозапуск сам
pc-local-the-headset-microphone-is-switched = Мікрофон шолома вмикають лише в шоломі
pc-local-monitors-are-placed-while-they-are = Монітори розставляються, поки вони є на стільниці
pc-local-the-headset-s-volume-is-changed = Гучність шолома змінюється, поки він підключений
pc-local-this-headset-s-volume-is-not = Гучність цього шолома з ПК не змінюється: лише його кнопками
# $which: the key or name that was asked for
pc-local-no-paired-headset = Немає сполученого шолома: { $which }
pc-local-several-headsets-have-this-name-give = Так названо кілька шоломів: назвіть ключем
pc-local-access-line-mistyped = Рядок access цього шолома в headsets.txt має помилку: спершу виправте його
pc-local-forgetting-not-saved = Шолом забуто, але це ще не збережено: Prostir пробує знову, і доки не вдасться, після перезапуску йому знову довірятимуть. Перевірте, чи є місце на диску і чи можна писати в теку налаштувань
pc-local-input-off-not-saved = Мишу й клавіатуру для цього шолома вимкнено, але це ще не збережено: Prostir пробує знову, і доки не вдасться, після перезапуску їх знову буде дозволено. Перевірте, чи є місце на диску і чи можна писати в теку налаштувань
pc-local-the-headset-s-system-does-not = Система шолома не дозволяє записувати мікрофон
# $pid (Number): the program's process number
pc-local-prostir-is-already-running-pid = Prostir уже працює (процес { $pid }), але не на цій сеансовій шині: його вікно відкривається з сеансу, де його запущено
pc-local-prostir-is-already-running = Prostir уже працює, але не на цій сеансовій шині: його вікно відкривається з сеансу, де його запущено
pc-local-this-prostir-was-started-by-another = Цей Prostir запустив інший, який не знайшов запущеного: цей не запускає ще один
pc-local-the-headset-does-not-show-its-arrangement = Шолом не показує свою розстановку на ПК
pc-local-give-both-angles-or-neither = Вкажіть обидва кути, убік і вгору, або жодного
pc-local-an-angle-is-out-of-range = Кут убік має бути в межах 180 градусів в обидва боки, кут угору чи вниз у межах 90
pc-local-a-length-is-a-number-of-metres = Відстань і ширина: число метрів більше за 0
pc-local-give-the-angles-a-distance-or-a-width = Нічого міняти: вкажіть кути, відстань або ширину
pc-local-the-arrangement-is-not-the-one-this-went-by = Розстановка вже не та, за якою зроблено запит
pc-local-the-distance-is-outside-what-the-headset-allows = Відстань поза межами, які дозволяє шолом
pc-local-no-monitors-yet = На ПК ще немає моніторів
pc-local-volume-0-to-100 = Гучність: число від 0 до 100

## src/pairing.rs

pc-pairing-wrong-pairing-codes = Неправильні коди сполучення
pc-pairing-someone-typed-wrong-codes-several = Хтось кілька разів ввів неправильний код. Нові спроби тепер чекають.
# $n (Number): minutes
pc-pairing-too-many-wrong-codes-try-again = Забагато неправильних кодів. Спробуйте за { $n } хв.
pc-pairing-another-headset-is-pairing-with-this = Інший шолом саме сполучається з цим ПК. Спробуйте за хвилину.
pc-pairing-pairing-is-not-open-on = Сполучення на цьому ПК не відкрито. На ПК відкрийте меню Prostir і натисніть «Сполучити новий шолом», потім спробуйте ще раз.
pc-pairing-no-code-was-typed-on-the = На ПК код не введено
pc-pairing-the-pc-has-no-dialog-for = На ПК немає вікна для коду. Виберіть «Навпаки: код на ноутбуці, ввести тут».
pc-pairing-headset = Шолом
pc-pairing-headset-paired = Шолом сполучено
# $name: the headset's name
pc-pairing-can-connect-now = { $name } тепер може підключатися.
pc-pairing-pairing-a-headset = Сполучення шолома
pc-pairing-type-this-code-in-the-headset = Введіть у шоломі код { $code }
pc-pairing-update-prostir-on-the-pc = Оновіть Prostir на ПК
# $headset, $pc: the versions of the app in the headset and on the PC
pc-pairing-the-headset-app-is-newer = Застосунок у шоломі новіший: { $headset }, а на ПК { $pc }. prostir.ishawyha.dev
pc-pairing-update-prostir-in-the-headset = Оновіть Prostir у шоломі
pc-pairing-the-headset-app-is-older = Застосунок у шоломі старіший: { $headset }, а на ПК { $pc }.
# $pc: the version on the PC; the headset did not say its own
pc-pairing-the-headset-app-is-older-unknown = Застосунок у шоломі старіший. На ПК { $pc }.
pc-pairing-the-headset-and-pc-builds-are = Збірки шолома й ПК з різних версій гілки
pc-pairing-the-headset-has = У шоломі { $headset }, а на ПК { $pc }. Оновіть обидва застосунки.

## src/sessions.rs

pc-sessions-this-pc-no-longer-trusts-this = Цей ПК більше не довіряє шолому. Сполучіть їх знову.
pc-sessions-another-headset-is-already-connected = До ПК уже підключено інший шолом.

## src/session/mod.rs

# $percent (Number): 0 to 100
pc-session-headset-battery = Заряд шолома: { $percent } %.
pc-session-the-headset-battery-is-low = Шолом скоро розрядиться
pc-session-the-headset-takes-no-commands = Шолом не виконує команд
pc-session-the-headset-does-not-answer = Шолом не відповідає
pc-session-the-headset-disconnected = Шолом відключився
pc-session-the-desktop-does-not-respond = Стільниця не відповідає
pc-deskside-the-desktop-worker-stopped = Робота Prostir зі стільницею на ПК зупинилася: монітори зникли, доки Prostir не запуститься знову

## src/input/mod.rs

pc-input-not-allowed = Керувати мишею з шолома на цьому ПК не дозволено. Дозволити знову можна після перезапуску Prostir.
pc-input-unavailable = Стільниця ПК не змогла відкрити введення. Кліки з шолома поки не діють.
pc-input-ask-title = Керування мишею й клавіатурою
pc-input-ask = { $name } хоче керувати мишею й клавіатурою на цьому ПК. Дозволити?
pc-input-ask-plain = { $name } хоче керувати мишею й клавіатурою на цьому ПК. Дозволити можна у вікні Prostir, розділ «Шоломи».
pc-input-ask-allow = Дозволити
pc-input-ask-later = Не зараз
pc-input-a-headset = Шолом

## src/wake.rs

pc-wake-new-headset-nearby = Новий шолом поруч
pc-wake-pair-it = Сполучити?
pc-wake-pair = Сполучити
pc-wake-to-pair-it-choose-pair-a = Щоб сполучити, виберіть «Сполучити новий шолом» у меню Prostir.

## src/errors.rs

pc-errors-the-pc-cannot-do-this = ПК цього не вміє
pc-errors-this-headset-is-not-allowed-to = Цьому шолому це не дозволено
pc-errors-no-such-display = Такого екрана немає
# $w, $h (Number): the size in pixels, $scale (Number): the scale in percent
pc-errors-the-pc-does-not-make-a = ПК не створює монітор { $w }x{ $h } { $scale } %
pc-errors-the-last-monitor-cannot-be-removed = Останній монітор прибрати не можна
pc-errors-no-active-window-on-the-pc = Немає активного вікна на ПК
pc-errors-the-pc-s-desktop-did-not = Стільниця ПК цього не зробила
pc-errors-the-encoder-did-not-start = Кодувальник не запустився
pc-errors-the-picture-could-not-be-taken = Зображення не знято
pc-errors-the-sound-could-not-be-switched = Звук не перемкнувся
pc-errors-the-mouse-is-on-none-of = Миша не на жодному з екранів
pc-errors-a-value-out-of-range = Неправильне значення
pc-errors-the-pc-s-screen-is-locked = Екран ПК заблоковано

## src/displays/arrange.rs

pc-displays-arrange-the-order-does-not-match-the = Порядок не збігається з моніторами

## src/displays/encoding.rs

# $n (Number): how many more displays have a note
pc-displays-encoding-more = (+{ $n } ще)
# $w, $h (Number): the picture's size in pixels, $codec: the codec's name
pc-displays-encoding-is-larger-than-the-headset-decodes = { $w }x{ $h }: більше, ніж шолом декодує в { $codec }

## src/displays/parts.rs

# $n (Number): how many it takes
pc-displays-parts-more-streams-than-the-headset-takes = більше потоків, ніж шолом бере ({ $n })

## src/displays/sound.rs

pc-displays-sound-the-microphone-is-not-ready-yet = Мікрофон ще не готовий

## src/encoder/choice.rs

# $encoder: the encoder's name, $max (Number): the sessions it opens at most
pc-encoder-choice-already-has = { $encoder }: уже відкрито { $max } { $max ->
    [one] сеанс
    [few] сеанси
   *[many] сеансів
}, більше не відкривається
# $encoder: the encoder's name, $why: what it said
pc-encoder-choice-did-not-start = { $encoder }: не запустився: { $why }
pc-encoder-cannot-turn-over = ця відеокарта не може перевернути картинку для шолома
# What a display's encoder is, when it is not the best for it.
# $encoder: its name, with the codec; $cpu, $copies, $reasons: yes or no
# $why: the encoders passed over and why, separated by semicolons
pc-encoder-note = { $encoder }{ $cpu ->
    [yes] , кодування процесором
   *[no] { "" }
}{ $copies ->
    [yes] , кадри йдуть через процесор
   *[no] { "" }
}{ $reasons ->
    [yes] { " " }({ $why })
   *[no] { "" }
}

## src/encoder/probe.rs

pc-encoder-probe-no-video-encoder-on-the-pc = На ПК немає відеокодувальника. Intel чи AMD: встановіть VA-плагін GStreamer (gst-plugin-va або gst-plugins-bad) і VA-драйвер. NVIDIA: драйвер NVIDIA і nvcodec з gst-plugins-bad. Будь-яка відеокарта: gst-plugins-ugly (x264, кодування процесором).

## src/worker/run/encoders.rs

# $n (Number): how many
pc-worker-run-encoders-encoders-do-not-respond-no-more = { $n ->
    [one] { $n } кодувальник не відповідає: нові не запускаються
    [few] { $n } кодувальники не відповідають: нові не запускаються
   *[many] { $n } кодувальників не відповідають: нові не запускаються
}
# $n (Number): how many times
pc-worker-run-encoders-did-not-respond-times = не відповідав { $n } { $n ->
    [one] раз
    [few] рази
   *[many] разів
}
pc-worker-run-encoders-the-source-of-the-frames-fails = джерело кадрів не працює
pc-worker-run-encoders-no-encoder-for-this-output = немає кодувальника для цього виходу
# $number (Number): the monitor's number
pc-worker-run-encoders-another-program-keeps-changing-the = Інша програма раз у раз змінює розмір монітора { $number }. Покажіть у ній вікно програми замість монітора, а тоді зніміть і знову вдягніть шолом.
pc-worker-run-encoders-monitor-size = Розмір монітора
# $used, $asked: codec names, like H.264 and HEVC
pc-worker-run-encoders-kept = лишився { $used }: { $asked } не запустився

## src/worker/run/outputs.rs

pc-worker-run-outputs-its-output-on-the-desktop-is = його вихід на стільниці зник
# $number (Number): the monitor's number
pc-worker-run-outputs-a-screen-sharing-program-changed-the = Програма, що показує екран, змінила розмір монітора { $number }. Розмір повернено, але показ може стрибати. Щоб цього не було, показуйте вікно програми, а не монітор.
pc-worker-run-outputs-screen-sharing = Показ екрана

## src/worker/run/tests.rs

pc-worker-run-tests-kept-h-264-hevc-did-not = лишився H.264: HEVC не запустився

## src/platform/linux/audio.rs

pc-audio-prostir-headset = Prostir: шолом
pc-audio-prostir-internal = Prostir (службовий)
pc-audio-prostir-headset-microphone = Prostir: мікрофон шолома

## src/platform/sound.rs

# $name: the driver, $url: where to get it, $device: the device to choose
pc-sound-needs-driver = Потрібен драйвер { $name }: { $url }. Після встановлення оберіть у програмах мікрофон «{ $device }».

### Settings window

## Сторінки

window-nav-overview = Огляд
window-nav-monitors = Монітори
window-nav-headsets = Шоломи
window-nav-sound = Звук
window-nav-quality = Якість
window-nav-look = Вигляд
window-quit-prostir = Вийти з Prostir
window-close-note-title = Prostir працює далі
window-close-note = Prostir працює далі у треї. Відкрити знову: значок Prostir у меню або в треї.
window-nav-first-run = Перший запуск

## Рядок стану під сторінками

window-side-loading = Підключення до Prostir
window-side-connected = { $name } підключено
window-side-taken-off = { $name } знято
window-side-connecting = Підключення { $name }
window-side-waiting = Очікування шолома
window-side-failed = Монітор не додано
window-side-not-running = Prostir не запущено
window-side-silent = Prostir не відповідає
window-side-old = Prostir старіший за це вікно
window-side-no-headsets = Шоломів ще немає

## Огляд

window-ov-title = Огляд
window-ov-connected-title = Шолом підключено
window-ov-connected-wifi = { $name } через Wi-Fi. Моніторів у шоломі: { $count }.
window-ov-connected-usb = { $name } через кабель USB. Моніторів у шоломі: { $count }.
window-ov-wifi-power-save = На Wi-Fi цього ПК увімкнено енергозбереження ({ $interface }). Воно може затримувати картинку на десятки мілісекунд. Допоможе кабель або вимкнене енергозбереження для цього з'єднання.
window-ov-taken-off-title = Шолом знято
window-ov-taken-off-body = { $name } на паузі: монітори чекають, поки шолом знову вдягнуть.
window-ov-battery = заряд шолома
window-ov-charging = заряджається
window-ov-fact-sound = Звук ПК
window-ov-fact-mic = Мікрофон шолома
window-ov-fact-profile = Профіль
window-ov-profile-none = Немає
window-ov-connecting-title = Підключення { $name }
window-ov-connecting-body = Шолом знайшов цей ПК. Встановлення захищеного з'єднання.
window-ov-waiting-title = Очікування шолома
window-ov-waiting-body = Відкрийте Prostir у шоломі поруч із цим ПК. Шолом знайде ПК сам, якщо вони в одній мережі.
window-ov-failed-title = Монітор не додано
window-ov-failed-body = { $name }: { $reason } Решта моніторів працює.
window-ov-failed-no-reason = { $name } не додано. Решта моніторів працює.
window-ov-retry = Спробувати ще раз
window-ov-open-monitors = Перейти до моніторів
window-ov-no-headsets-title = Сполучіть перший шолом
window-ov-no-headsets-body = Цей ПК ще не знає жодного шолома. Перший запуск проведе через усе за чотири кроки.
window-ov-no-headsets-go = Почати перший запуск
window-ov-pair-new = Сполучити новий шолом
window-ov-problems = Потребує уваги
window-ov-monitors = Монітори в шоломі
window-ov-monitors-empty = Монітори з'являться тут, коли шолом підключиться.
window-ov-pc = Цей ПК
window-ov-pc-name = Назва в мережі
window-ov-pc-desktop = Стільниця
window-ov-autostart = Запускати разом із системою
window-ov-autostart-desc = Prostir чекатиме на шолом після входу в систему. Вікно при цьому не відкривається.
window-ov-autostart-here-not = На цьому ПК налаштовується разом зі стільницею.
window-ov-counting = Рахувати цей ПК серед користувачів
window-ov-counting-desc = Раз на день один запит, що каже лише, що Prostir використовували: без назви, адреси й налаштувань.

## Питання про підрахунок, поки немає відповіді

window-count-ask-title = Рахувати цей ПК серед користувачів Prostir?
window-count-ask-body = Prostir безкоштовний і без реклами. Число ПК, на яких він працює, це єдиний спосіб зрозуміти, чи варто розвивати його далі. Раз на день надсилається лише дата і більше нічого; перший раз ще й повідомлення, що Prostir встановлено. Нічого про вас не надсилається.
window-count-ask-later = Через сервіс GoatCounter. Без відповіді «Так» нічого не надсилається. Змінити відповідь можна будь-коли на сторінці «Огляд» або в треї.
window-count-ask-yes = Так
window-count-ask-no = Ні
window-count-ask-yes-name = Так, рахувати цей ПК
window-count-ask-no-name = Ні, не рахувати цей ПК
window-count-ask-privacy = Політика конфіденційності
window-count-ask-privacy-url = https://prostir.ishawyha.dev/uk/privacy.html#counting

## Стан монітора

window-state-streaming = Передається
window-state-starting = Запускається
window-state-failed = Не додано
window-state-absent = Не під'єднано
window-state-paused = На паузі
window-state-kept = Чекає на шолом
window-state-shown = Показано в шоломі
window-state-hidden = Приховано

## Короткі значення

window-sound-in-headset = У шоломі
window-sound-on-pc = На ПК
window-on = Увімкнено
window-off = Вимкнено
window-percent = { $n } %
window-decimal-separator = ,

## Prostir не запущено

window-loading-title = Підключення до Prostir
window-nr-title = Prostir не запущено
window-nr-body = Налаштування беруться з Prostir, що працює у фоні. Запустіть його, і вікно оновиться само.
window-nr-start = Запустити Prostir
window-nr-starting = Запуск Prostir
window-nr-failed-title = Prostir не запустився
window-nr-failed-body = Запустіть prostir у терміналі, щоб побачити, що йому заважає.
window-nr-no-program = Програми prostir не знайдено. Перевірте, чи встановлено Prostir.
window-nr-old-title = Ця версія Prostir старіша за вікно
window-nr-old-body = Prostir працює, але ця його версія не працює з вікном налаштувань. Оновіть Prostir і спробуйте ще раз.
window-nr-retry = Спробувати ще раз
window-nr-silent-title = Prostir не відповідає
window-nr-silent-body = Prostir працює, але не відповів цьому вікну. Вікно запитує ще раз само.
window-nr-no-bus = Немає сеансової шини D-Bus, тож вікно не може зв'язатися з Prostir.

## Монітори

window-mon-title = Монітори
window-mon-sub = Так їх бачить стільниця ПК: миша переходить між моніторами там, де вони стикаються.
window-mon-sub-around = Так монітори стоять навколо вас у шоломі. Шолом ставить кожен туди, куди можна поставити рукою.
window-mon-flat = Пласка
window-mon-arc = Навколо вас
window-mon-hint-flat = Перетягніть монітор або виберіть його й рухайте стрілками. Він прилипне до сусіда.
window-mon-hint-flat-headset = Поки шолом підключено, розстановку задає він. Щоб змінити її, перейдіть на вигляд «Навколо вас».
window-mon-hint-around = Перетягніть монітор або виберіть його й рухайте стрілками, із Shift крок більший. Біля сусіда він прилипне.
window-mon-ahead = Прямо
window-mon-other-pc = Інший ПК
# $pc (String): назва іншого ПК; $n (Number): місце монітора серед моніторів цього ПК
window-mon-other-n = { $pc } { $n }
# $n (String): відстань у метрах, наприклад 1,4
window-mon-metres = { $n } м
# $n (String): розмір у дюймах, наприклад 43
window-mon-inches = { $n }″
window-mon-distance = Відстань
window-mon-distance-all = Усі монітори разом
window-mon-diagonal = Розмір
window-mon-held = Цей монітор зараз у руці в шоломі. Його можна переставити, коли його відпустять.
window-mon-arrange = Розстановка
window-mon-mode = Розкладка
window-mon-mode-around = Навколо мене
window-mon-mode-wall = Стіна
window-mon-mode-lying = Лежачи
window-mon-curve = Вигин
window-mon-curve-flat = Без вигину
window-mon-curve-gentle = Легкий
window-mon-curve-strong = Сильний
window-mon-curve-none = Цей шолом не малює вигнуті монітори.
window-mon-follow = Слідом за головою
window-mon-cinema = Кінотеатр
window-mon-locked = Заблоковано
window-mon-line-up = Вирівняти
window-mon-in-front = Перед собою
window-mon-reset = Скинути
window-mon-reset-ask = Скинути розстановку? Монітори стануть перед вами за розкладкою, стандартного розміру.
window-mon-edit-waiting = З'явиться, коли шолом підключиться.
window-mon-edit-lacks = Цей шолом не дає ПК змінювати його розстановку. Оновіть Prostir у шоломі.
window-mon-edit-off = Шолом не підключено. Розстановку видно, змінити не можна.
window-mon-edit-cinema = Кінотеатр увімкнено. Щоб переставляти монітори, вимкніть його.
window-mon-edit-stale = Монітор щойно перемістили в шоломі. Вигляд оновлено, спробуйте ще раз.
window-mon-edit-busy = Зараз не можна: монітор у руці або увімкнено кінотеатр.
window-mon-edit-slow = Шолом не відповідає.
window-mon-empty = Поки немає моніторів, які можна показати.
window-mon-selected = Вибраний монітор
window-mon-none = Виберіть монітор на карті.
window-mon-size = { $w } × { $h }
window-mon-size-scaled = { $w } × { $h }, масштаб { $scale } %
window-mon-size-at-scale = { $w } × { $h } · { $scale } %
window-mon-scale = Масштаб
window-mon-scale-auto-desc = Поки шолом підключено, він обирає масштаб за тим, наскільки великим показує монітор.
window-mon-scale-percent = Масштаб, %
window-mon-scale-auto = Авто
window-mon-scale-auto-at = Авто, { $scale } %
window-mon-main = Головний монітор
window-mon-main-desc = Тут панель і нові вікна.
window-mon-remove = Прибрати монітор
window-mon-remove-named = Прибрати { $name }
window-mon-in-headset = У шоломі
window-mon-shown = Показано
window-mon-hidden = Приховано
window-mon-laptop = Екран ноутбука
window-mon-pc-screen = Екран ПК
window-mon-add = Додати монітор
window-mon-add-desc = Новий монітор з'явиться поруч з іншими.
window-mon-placing = { $name }: розставляється…
window-mon-add-full = Досягнуто ліміту. Моніторів у шоломі: { $max }.
window-mon-add-offline = Монітор з'явиться в шоломі, коли той підключиться.
window-mon-failed = Не додано: { $reason }
window-mon-kept = Чекають на шолом
window-mon-kept-desc = Збережено для наступного шолома: з'являться, коли він підключиться.

## Шоломи

window-hs-title = Шоломи
# $address (String): адреси ПК через кому
window-hs-address = Адреса цього ПК для шолома, що не знаходить його сам: { $address }
window-hs-sub = Шоломи, яким цей ПК довіряє. Новому шолому код потрібен лише раз.
window-hs-now = Підключено зараз
window-hs-last = Востаннє { $when }
window-hs-never = Востаннє: невідомо
window-hs-app = Prostir { $app }, ключ { $key }
window-hs-key = Ключ { $key }
window-hs-input = Керування мишею й клавіатурою
window-hs-input-desc = Кліки, коліщатко, дотики й миша за поглядом із цього шолома.
window-hs-input-ask = { $name } хоче керувати мишею й клавіатурою на цьому ПК. Дозволити?
window-hs-input-allow = Дозволити
window-hs-input-later = Не зараз
window-ago-now = щойно
window-ago-minutes = { $n ->
    [one] { $n } хв тому
    [few] { $n } хв тому
   *[many] { $n } хв тому
}
window-ago-hours = { $n ->
    [one] { $n } год тому
    [few] { $n } год тому
   *[many] { $n } год тому
}
window-ago-days = { $n ->
    [one] { $n } день тому
    [few] { $n } дні тому
   *[many] { $n } днів тому
}
window-hs-forget = Забути
window-hs-forget-named = Забути { $name }
window-hs-forget-ask = Забути { $name }? Щоб підключитися знову, йому знадобиться код.
window-hs-cancel = Скасувати
window-hs-empty-title = Ще немає сполучених шоломів
window-hs-empty-body = Відкрийте Prostir у шоломі поруч із цим ПК і сполучіть їх кодом.
window-hs-pair-hint = Щоб сполучити новий шолом, відкрийте в ньому Prostir поруч із цим ПК: ПК покаже тут код, який треба ввести в шоломі.
window-hs-guest-name = { $name } (гість)
window-hs-profiles = Профілі в { $name }
window-hs-profile-n = Профіль { $n }
window-hs-profile-in-use = Увімкнено зараз
window-hs-profile-rename = Перейменувати
window-hs-profile-rename-named = Перейменувати { $name }
window-hs-profile-name = Нова назва для { $name }
window-hs-profile-save = Зберегти
window-hs-profile-number = Назва не може бути лише числом: число означає місце профілю.
window-hs-profiles-note = Назва з’являється в меню шолома. Порожня назва повертає номер.

## Сполучення

window-pair-title = Сполучення відкрито
window-pair-left = ще { $time }
window-pair-wait = Відкрийте Prostir у новому шоломі поруч із цим ПК. Шолом знайде ПК і покаже код або попросить код звідси.
window-pair-waiting = Очікування нового шолома
window-pair-type = { $name } показує код. Введіть його тут:
window-pair-pc-code = Введіть цей код у шоломі:
window-pair-code = Код із шолома
window-pair-go = Сполучити
window-pair-checking = Перевірка коду
window-pair-stop = Зупинити сполучення
window-pair-attempt = { $name } зараз сполучається.
window-pair-stop-attempt = Зупинити цю спробу
window-pair-wrong = Код не підійшов. Перевірте цифри на шоломі й введіть ще раз.
window-pair-done = { $name } сполучено. Далі він підключатиметься сам.
window-pair-expired = Час сполучення минув. Відкрийте його знову, коли шолом буде поруч.
window-pair-reopen = Відкрити знову
window-pair-close = Закрити
# $address (String): адреси ПК через кому
window-pair-address = Якщо шолом не знаходить ПК сам, введіть у ньому адресу ПК: { $address }
window-pair-firewall = Шолом не бачить ПК? Дозвольте на брандмауері порти 47830/tcp і 47831/udp.

## Звук

window-snd-title = Звук
window-snd-sub = Звук ПК і мікрофон шолома.
window-snd-where = Де грає звук ПК
window-snd-where-desc = У шоломі: колонки ПК мовчать, поки шолом підключено.
window-snd-volume = Гучність
window-snd-volume-desc = Та сама, що на кнопках шолома і в системі.
window-snd-volume-off = Гучність змінюється, коли шолом підключено.
window-snd-volume-headset = Змінюється кнопками шолома.
window-snd-mic = Мікрофон шолома на ПК
window-snd-mic-desc = Програми на ПК бачать його як мікрофон «Prostir».
window-snd-mic-ready = Мікрофон «Prostir» готовий
window-snd-mic-off = Вимкнено: програми на ПК мікрофона шолома не бачать
window-snd-mic-in-headset = Вмикається й вимикається в шоломі.
window-snd-mic-waiting = Мікрофон з'явиться, коли шолом підключиться.
window-snd-mic-not-allowed = Шолом не дозволив мікрофон. Дозвольте його для Prostir у налаштуваннях шолома, серед дозволів програм.
window-snd-mic-failed = Мікрофон не вдалося створити: { $reason }

## Якість

window-q-title = Якість
window-q-sub = Як монітори кодуються для шолома.
window-q-bitrate = Бітрейт
window-q-bitrate-desc = Зараз { $n } Мбіт/с на кожен монітор. Більше: чіткіше, але потрібна швидша мережа.
window-q-bitrate-desc-large = Зараз { $n } Мбіт/с на кожен монітор, { $large } для моніторів 2560x1440 і більших по USB. Більше: чіткіше, але потрібна швидша мережа.
window-q-mbit = { $n }
window-q-sharp = Чіткіший текст
window-q-sharp-desc = Повільніше кодування, з яким дрібний текст чіткіший.
window-q-sharp-desc-by-size = Повільніше кодування, з яким дрібний текст чіткіший. За замовчуванням для всіх моніторів; той, що з ним не встигає, кодується швидше.
window-q-sharp-slowed = Із чіткішим текстом ПК не встигав кодувати деякі монітори, тому для них увімкнено швидше кодування.
window-q-codec = Кодек
window-q-codec-desc = HEVC, де ПК і шолом це вміють, інакше H.264.
window-q-cpu = Кодувати процесором
window-q-cpu-desc = Навіть там, де могла б відеокарта.
window-q-using-gpu = Зараз: { $codec } на відеокарті
window-q-using-cpu = Зараз: { $codec } на процесорі
window-q-using-none = Почнеться разом із моніторами.

## Вигляд

window-look-title = Вигляд
window-look-sub = Тема, палітра й мова цього вікна.
window-look-theme = Тема
window-look-system = Як у системі
window-look-light = Світла
window-look-dark = Темна
window-look-now-light = Зараз у системі світла.
window-look-now-dark = Зараз у системі темна.
window-look-now-none = Система не каже, яку тему воліє: показано темну.
window-look-palette = Палітра
window-look-palette-ink = Prostir
window-look-palette-graphite = Нейтральна
window-look-palette-desc = Prostir має відтінок синього. Нейтральна лише сіра, тож нічого не відтінює монітори.
window-look-lang = Мова
window-look-lang-more = Інші мови: покладіть файл .ftl у { $dir }
# $names (String): the people who translated the language, separated by commas
window-look-lang-credit = Переклад: { $names }
window-look-local = Prostir не запущено: вибір діє, поки відкрите це вікно.
window-look-file = Файл теми
window-look-file-ok = Застосовано. Зміни у файлі видно одразу, перезапуск не потрібен.
window-look-file-none = Файлу немає: діє вбудована тема. Створіть його, щоб змінити кольори чи розміри.
window-look-file-issues = Ці значення не прочитано, замість них вбудовані:
window-look-file-contrast = Замалий контраст (текст і краї елементів керування):
window-look-create = Створити файл
window-look-open = Відкрити теку
window-issue-not-toml = Файл не читається як TOML: { $why }
window-issue-format = format = { $value }: це вікно читає лише формат 1, тож файл не використано.
window-issue-bad = { $at } = { $value } тут не підходить
window-issue-unknown = { $at }: такого ключа немає
window-issue-font = { $at }: шрифт не читається ({ $why })
window-issue-unreadable = Файл не читається: { $why }
window-contrast-line = { $scheme }: { $fg } на { $bg } дає { $ratio }:1, треба { $need }:1
window-scheme-light = Світла
window-scheme-dark = Темна

## Перший запуск

window-fr-title = Перший запуск
window-fr-step = Крок { $n } з { $total }
window-fr-back = Назад
window-fr-next = Далі
window-fr-done = Готово
window-fr-1-title = Установіть Prostir у шоломі
window-fr-1-body = Увімкніть на шоломі режим розробника, підключіть його кабелем USB і встановіть файл prostir.apk з тієї самої версії, що й на ПК.
window-fr-1-link = Відкрити сторінку версій
window-fr-2-title = Відкрийте Prostir у шоломі поруч із цим ПК
window-fr-2-body = Шолом і ПК мають бути в одній мережі Wi-Fi. Шолом знайде цей ПК сам.
window-fr-2-looking = Пошук шолома в мережі
window-fr-2-found = { $name } бачить цей ПК
window-fr-2-closed = Сполучення закрито, тож новий шолом не знайде цей ПК.
window-fr-2-asks = Шолом попросить код, щойно знайде цей ПК.
window-fr-3-title = Сполучіть кодом
window-fr-3-body = Код потрібен один раз: далі цей шолом підключатиметься сам.
window-fr-3-wait = Коли шолом попросить код, ПК покаже його тут.
window-fr-4-title = Запускати Prostir разом із системою?
window-fr-4-body = Тоді шолом знаходитиме ПК одразу після входу. Без вікон і без зайвої роботи: поки шолома немає, Prostir лише чекає.

## Повідомлення після дії

window-notice-failed = Не вдалося: { $why }
window-notice-timeout = Prostir не відповів вчасно. Спробуйте ще раз.
window-notice-not-running = Prostir не запущено, тож зміну не збережено.
window-notice-broken = Prostir відповів щось незрозуміле для цього вікна: { $why }
window-notice-close = Закрити повідомлення

### Headset app

## Слова з багатьох місць

headset-off = Вимкнено
headset-on = Увімкнено
headset-show = Показувати
headset-hide = Сховати
headset-cancel = Скасувати
headset-connect = Підключитися
headset-menu = Меню
headset-focus = Фокус
headset-cinema = Кінотеатр
headset-line-up = Вирівняти
headset-percent = { $value } %

## Заголовок і вкладки

headset-status-update-needed = Потрібне оновлення
headset-status-pairing = Сполучення…
headset-status-connected = Підключено до { $pc }
headset-status-searching = Шукаю ПК…
headset-change-pc = Змінити ПК
headset-tab-quick = Швидке
headset-tab-monitors = Монітори
headset-tab-profiles = Профілі
headset-tab-settings = Налаштування

## Меню на долоні

headset-wrist-in-front = Перед собою
headset-wrist-mouse = Де миша?
headset-wrist-screenshot = Знімок
headset-battery-level = { $percent } %
headset-battery-charging = { $percent } % · заряджається

## До ПК: привітання і знайдені ПК

headset-welcome-title = Prostir показує монітори вашого ПК
headset-welcome-pc-app = Які ПК підходять: { $site }
headset-welcome-install = Встановіть Prostir на ПК
headset-welcome-start = Запустіть його
headset-welcome-start-note = У треї з'явиться іконка Prostir.
headset-welcome-finds = Шолом знайде ПК сам
headset-welcome-finds-wifi = У тій самій мережі Wi-Fi.
headset-welcome-finds-wifi-usb = У тій самій мережі Wi-Fi або через кабель USB.
headset-connect-searching = Шукаю ПК у мережі…
headset-connect-found = Знайдено
headset-found-cable = кабель
headset-connect-blocked = видно в мережі, але з'єднання блокується.
headset-connect-allow-port = Дозвольте в брандмауері ПК порт TCP 47830.
headset-connect-type-ip = Ввести IP вручну
headset-connect-new-title = Не бачу ПК з Prostir
headset-connect-new-pair = На ПК відкрийте меню Prostir і натисніть «Сполучити новий шолом».
headset-connect-or-type = Або введіть адресу ПК: її видно у вікні Prostir на ПК.
headset-connect-or-usb = Або під'єднайте шолом до ПК кабелем USB.
headset-connect-silent-title = ПК не відповідає
headset-connect-silent-check = Перевірте, що Prostir працює на ПК і ПК у тій самій мережі.
# Після назви ПК у списку знайдених
headset-connect-pairing-open = сполучення відкрите
headset-key-delete = Стерти
headset-key-done = Готово

## Сполучення

headset-pairing-with = Сполучення з { $pc }
headset-pairing-failed = Код не підійшов. Спробуйте ще раз
headset-pairing-busy = Інший шолом саме сполучається з цим ПК. Спроба повториться за мить.
headset-pairing-type-on-pc = Введіть цей код у віконці Prostir на ПК:
headset-pairing-once = Це потрібно лише один раз для кожного ПК.
headset-pairing-other-way-type-here = Навпаки: код на ПК, ввести тут
headset-pairing-type-pc-code = Введіть код, який показує ПК
headset-pairing-where-pc-code = (сповіщення або іконка Prostir у треї):
headset-pairing-other-way-type-on-pc = Навпаки: код у шоломі, ввести на ПК
headset-offer-new = Новий ПК
headset-offer-wrong-codes = Код не підійшов кілька разів
headset-offer-forgotten = ПК більше не знає цей шолом
headset-offer-pc-refused = Сполучення на ПК не почалося
headset-offer-own-pc = Сполучайте шолом лише зі своїм ПК.
headset-offer-code = Потрібно ввести код з одного пристрою на іншому.
headset-offer-pair = Сполучити
headset-offer-try-again = Спробувати ще
headset-offer-pair-again = Сполучити знову
headset-offer-not-now = Не зараз

## Версії, що не з'єднуються

headset-update-headset = Оновіть застосунок у шоломі
headset-update-pc = Оновіть Prostir на ПК
headset-update-versions = Версія на ПК: { $pc }, у шоломі: { $headset }.
headset-update-versions-differ = Різні версії не можуть з'єднатися.
headset-update-pc-from = Завантажте нову версію для ПК з
headset-update-connects-by-itself = Шолом сам підключиться, щойно версії зійдуться.
headset-store-update-library = Оновіть Prostir у бібліотеці шолома:
headset-store-update-apk = Встановіть новий APK з
headset-store-not-confirmed = Не вдалося підтвердити, що Prostir отримано з { $store }

## Поради першого запуску

headset-intro-title = Монітори вже тут. Кілька порад:
headset-intro-menu = Меню
headset-intro-menu-text = Кругла кнопка під головним монітором або кнопка меню чи X на лівому контролері.
headset-intro-move = Перенести монітор
headset-intro-move-text = Тримайте grip і наводьте. Руками: щипок і тримати пів секунди.
headset-intro-line-up = Вирівняти
headset-intro-line-up-text = Кнопка A прибирає шви між моніторами. Відпущений біля іншого монітор пристає сам.
headset-intro-finger = Пальцем
headset-intro-finger-text = Коли руки в полі зору, меню можна просто торкатися, як планшет.
headset-intro-off = Зняли шолом
headset-intro-off-text = Через 10 с вікна, звук і мікрофон повертаються на ПК.
headset-intro-done = Зрозуміло

## Швидке

headset-profiles = Профілі
headset-profile-n = Профіль { $n }
headset-profiles-all = Усі профілі
headset-profiles-none-short = Профілів ще немає
headset-layout-lying = Лежачи
headset-quick-in-front = Перед собою
headset-quick-in-front-state = Повернути все до себе
headset-keyboard-window = Вікно на клавіатуру
headset-pc-sound = Звук ПК
headset-sound-in-headset = У шоломі
headset-sound-on-pc = На ПК
headset-microphone = Мікрофон
headset-quick-mic-headset = Мікрофон шолома
headset-quick-mic-pc = Мікрофон ПК
headset-quick-detach = Відкріпити вікно
headset-quick-detach-full = Уже три: закрийте одне
headset-quick-detach-state = Активне вікно ПК окремо
headset-quick-window-here = Вікно сюди
headset-quick-window-here-state = На монітор перед вами
headset-quick-screenshot = Знімок екрана
headset-quick-screenshot-state = Монітора перед вами

## Монітори

headset-monitor-n = Монітор { $n }
headset-window-n = Вікно { $n }
headset-place-left = ліворуч
headset-place-middle = по центру
headset-place-right = праворуч
headset-place-above = згори
headset-place-below = знизу
headset-monitor-remove-confirm = Прибрати? Ще раз
headset-monitor-primary = Головний
headset-monitor-make-primary = Зробити головним
headset-pc-display = Екран ПК
headset-pc-display-named = Екран { $name }
headset-laptop-screen = Екран ноутбука
headset-pc-display-not-connected = не підключено
headset-pc-display-shown = Показано
headset-pc-display-hidden = Приховано
headset-pc-displays = Екрани ПК
headset-pc-display-limit = досягнуто межі ПК
headset-pc-input-off = Керування мишею вимкнено на ПК. Увімкнути можна у вікні Prostir на ПК, розділ «Шоломи».
headset-page-of = Сторінка { $page } з { $pages }
headset-scale = Масштаб
headset-scale-auto = Авто
headset-monitors-line-up = Вирівняти: прибрати шви (кнопка A)
headset-add-monitor = Додати монітор
headset-monitors-at-most =
    { $count ->
        [one] Максимум { $count } монітор
        [few] Максимум { $count } монітори
       *[many] Максимум { $count } моніторів
    }
headset-layout = Розкладка
headset-layout-reset = Скинути
headset-layout-reset-confirm = Скинути? Ще раз
headset-layout-around = Навколо мене
headset-layout-wall = Стіна
headset-curve = Вигин
headset-curve-flat = Без вигину
headset-curve-gentle = Легкий
headset-curve-strong = Сильний
headset-follow-head = Слідом за головою
headset-magnet = Прилипання
headset-drag = Тягнути
headset-drag-one = Один монітор
headset-drag-row = Ряд
headset-drag-all = Усі разом
headset-drag-locked = Заблоковано
headset-cinema-screen = Екран для кінотеатру
headset-profile-replace = Замінити?

## Профілі

headset-profile-new = Новий профіль
headset-profile-save-here = Зберегти сюди
headset-profile-delete-confirm = Видалити? Ще раз
headset-profiles-none = Розставте монітори й натисніть «Новий профіль»: розстановка збережеться, і до неї можна повернутися одним натисканням.
headset-profiles-at-most =
    { $count ->
        [one] Щонайбільше { $count } профіль
        [few] Щонайбільше { $count } профілі
       *[many] Щонайбільше { $count } профілів
    }
headset-profiles-rename-hint = Назву профілю можна змінити у вікні Prostir на ПК.
headset-note-profile-deleted = Профіль «{ $name }» видалено
headset-note-profiles-full =
    { $count ->
        [one] Уже { $count } профіль: спершу видаліть зайвий
        [few] Уже { $count } профілі: спершу видаліть зайвий
       *[many] Уже { $count } профілів: спершу видаліть зайвий
    }

## Налаштування

headset-section-look = Вигляд
headset-section-controls = Керування
headset-section-sound = Звук
headset-section-language = Мова
headset-section-pc = ПК
headset-section-paired = Сполучені ПК
headset-section-help = Довідка

## Налаштування: вигляд

headset-background = Фон
headset-background-black = Чорний
headset-background-room = Кімната
headset-background-dimmed = Притемнена
headset-background-own = Своє фото
headset-background-own-where = Своє фото: панорама 360° у файлі
headset-sky-night = Ніч
headset-sky-sunset = Захід
headset-sky-space = Космос
headset-sky-aurora = Сяйво
headset-focus-dim-others = Затемнювати інші
headset-focus-note = Монітори, на яких немає миші, темнішають.
headset-keyboard-window-note = Показує справжній стіл. Поставте вікно на клавіатуру.
headset-keyboard-window-note-tracked = Показує справжній стіл. Поки шолом бачить клавіатуру, вікно рухається разом із нею.
headset-keyboard-window-follows = Лежить на клавіатурі й рухається разом із нею.
headset-rest = Нагадування про відпочинок
headset-rest-every-20 = Кожні 20 хв
headset-rest-hourly = Щогодини
headset-brightness = Яскравість моніторів

## Налаштування: керування

headset-hands = Руки
headset-hands-use = І керувати
headset-gaze-mouse = Миша за поглядом
headset-gaze-mouse-note = Подивились на інший монітор: миша переходить туди.
headset-gaze-mouse-unavailable = Цей ПК не дає переміщати мишу.
headset-menu-size = Розмір меню
headset-menu-size-normal = Звичайний
headset-menu-size-large = Великий
headset-palm-menu = Меню на долоні
headset-palm-menu-left = На лівій руці
headset-palm-menu-right = На правій руці
headset-display-rate = Частота екрана шолома
headset-display-rate-normal = { $hz } Гц
headset-display-rate-saver = { $hz } Гц, довше від заряду
headset-display-rate-note = Відео йде 60 кадрів на секунду, тож { $hz } Гц його не обрізає.
headset-display-rate-now = Зараз екран показує { $hz } Гц.
headset-menu-button = Кругла кнопка меню біля монітора

## Налаштування: звук

headset-sound-plays = Звук ПК грає
headset-sound-apps-hear = Програми на ПК чують
headset-sound-mic-headset = Мікрофон шолома
headset-sound-mic-pc = Мікрофон ПК
headset-sound-mic-denied-1 = Prostir не має доступу до мікрофона. Дозвольте його
headset-sound-mic-denied-2 = в налаштуваннях шолома (дозволи застосунків).
headset-sound-ask-again = Спитати ще раз
headset-sound-from-screen = Звук з боку екрана
headset-sound-from-screen-note = Звук лунає з того монітора, де вікно, яке грає.
headset-sound-about-1 = Поки шолом підключено, звук із ПК грає в шоломі,
headset-sound-about-2 = а програми на ПК чують мікрофон шолома.
headset-sound-about-3 = Мікрофон вмикається, лише коли програма записує.
headset-sound-about-4 = Коли шолом знято, звук і мікрофон повертаються на ПК.

## Налаштування: мова, час і дата

headset-language-title = Мова меню · Language
headset-language-like-pc = Як на ПК
headset-language-like-system = Як у системі
headset-language-more = Більше…
headset-language-problems = Деякі рядки файлу мови { $language } не прочитано: вони англійською
headset-language-missing = Немає файлу мови { $language }: меню англійською
headset-time = Час
headset-date = Дата
headset-date-like-menu = Мовою меню

## Налаштування: ПК

headset-pc-not-connected = Доступно, коли ПК підключено.
headset-pc-quality = Якість відео
headset-pc-quality-economy = Економна
headset-pc-quality-normal = Звичайна
headset-pc-quality-high = Висока
headset-pc-encoding-on = Кодує
headset-pc-gpu = Відеокарта
headset-pc-cpu = Процесор
headset-pc-codec = Кодек
headset-pc-codec-note = HEVC: найчіткіший текст. H.264: менше пам'яті на ПК.
headset-pc-sharp = Чіткіший текст (+2 мс)
headset-pc-notifications = Сповіщення ПК у шоломі
headset-no-limits = Без обмежень
headset-no-limits-note = Більше моніторів і екранів, ніж радить Prostir. Можливі пропуски кадрів, нагрів і швидша розрядка.
headset-streams-at-most = На цьому шоломі разом щонайбільше { $count } { $count ->
    [one] екран
    [few] екрани
   *[many] екранів
}
headset-add-limit-together = До { $count } { $count ->
    [one] монітора чи екрана ПК
    [few] моніторів і екранів ПК
   *[many] моніторів і екранів ПК
}
headset-paired-pcs = Сполучені ПК
headset-paired-none = Немає
headset-paired-forget-confirm = Забути? Ще раз
headset-paired-forget = Забути
headset-paired-more = І ще { $count }

## Налаштування: довідка

headset-hint-finger = Пальцем: торкніться кнопки або тягніть меню за порожнє місце
headset-hint-hand = Здалеку рукою: щипок натискає, щипок з утриманням переносить
headset-hint-rest = Долоня донизу: рука в спокої й не наводить. Долоня боком: рука наводить.
headset-hint-controller = Контролер: курок натискає, grip переносить
headset-hint-stick = Стік, поки тримаєте: відстань і розмір. A: вирівняти
headset-help-show-tips = Показати підказки знову
# $names (String): the people who translated the language, separated by commas
headset-help-translators = Переклад: { $names }

## Біля моніторів

headset-attach = Прикріпити
headset-adding-monitor = Монітор додається…

## Повідомлення

headset-ask-waiting = Зачекайте…
headset-rest-eyes = Перепочиньте очі: 20 секунд подивіться вдалину
headset-rest-hour = Година в шоломі: час на коротку перерву
headset-toast-screenshot-saved = Знімок збережено: { $path }
headset-toast-profile-saved = Збережено в «{ $name }»
headset-toast-profile-switched = Увімкнено «{ $name }»
headset-error-send = Не вдалося надіслати на ПК: { $error }
headset-error-not-connected = Немає з'єднання з ПК
headset-error-too-big = { $name }: { $size } ({ $codec }) завеликий, щоб цей шолом його показав
headset-error-cameras = Камери недоступні: { $error }
headset-error-cameras-lost = Камери перестали працювати: «Кімната» і «Притемнена» повернуться після наступного запуску застосунку.
headset-error-keyboard-window = Вікно на клавіатуру зараз не вдається показати: після наступного запуску застосунку буде ще одна спроба.
headset-layers-hidden = { $count ->
    [one] Забагато, щоб показати все разом: { $count } найдальший монітор поки сховано
    [few] Забагато, щоб показати все разом: { $count } найдальші монітори поки сховано
   *[many] Забагато, щоб показати все разом: { $count } найдальших моніторів поки сховано
}
headset-video-trouble = Немає картинки, відновлення…
headset-display-paused = Пауза
headset-picture-no-room = Не вміщається зараз
headset-display-paused-locked = Пауза: екран ПК заблоковано
headset-display-paused-secure = Пауза: ПК питає дозволу на своєму екрані
headset-video-no-decoder = цей шолом не має декодера { $codec }
headset-video-bad-size = цей шолом не декодує { $codec } розміру { $size }
headset-video-no-surface = шолом не зміг показати цю картинку
headset-video-stopped = декодер відео зупинився
headset-video-undecodable = шолом не зміг декодувати цю картинку
headset-video-not-shown = Не показано: { $reason }
headset-video-failed = { $name } не показано: { $reason }
headset-error-not-ip = «{ $typed }» не є IP-адресою
headset-error-save-settings = Не вдалося зберегти налаштування: { $error }
headset-error-save-desk = Не вдалося зберегти розстановку: { $error }
headset-error-save-profiles = Не вдалося зберегти профілі: { $error }
headset-error-save-keyboard = Не вдалося зберегти місце вікна на клавіатуру: { $error }
headset-error-save-files = Не вдалося зберегти зміни: { $error }
# Після «Не вдалося зберегти ...: », коли файл лишається як є (від новішої версії застосунку або нечитаний)
headset-save-left = файл від іншої версії або нечитаний, лишається як є
headset-pc-usb = ПК (USB)
headset-bye-pc-quit = Програму на ПК закрито
headset-bye-forgotten = ПК більше не знає цей шолом. Сполучіть знову
headset-bye-pc-ended = ПК завершив з'єднання
headset-bye-stopped-on-pc = Показ екрана зупинено на ПК
headset-bye-silence = Немає зв'язку з ПК

## Під кнопкою, яку натиснули в меню

headset-note-monitor-added = Монітор додано
headset-note-monitor-removed = Монітор прибрано
headset-note-window-closed = Вікно повернуто на монітори
headset-note-primary = Тепер це головний монітор
headset-note-display-shown = Екран ПК показано
headset-note-display-hidden = Екран ПК приховано
headset-note-scale = Масштаб змінено
headset-note-scale-auto = Масштаб іде за розміром монітора
headset-note-no-limits-on = Можна більше моніторів і екранів
headset-note-no-limits-off = Знову рекомендовані межі
headset-note-sound-headset = Звук ПК грає в шоломі
headset-note-sound-pc = Звук ПК грає на ПК
headset-note-encoding = Налаштування відео застосовано
headset-note-window-detached = Вікно відкріплено
headset-note-window-here = Вікно перенесено сюди
headset-note-layout = Монітори розставлено заново
headset-note-lined-up = Шви прибрано
headset-note-in-front = Усе перед вами
headset-note-reset = Монітори стоять так, як їх ставить розкладка
headset-note-locked = Розстановку заблоковано. Щоб рухати монітори, у меню: Тягнути, Один монітор
headset-note-keyboard-untracked = Шолом не відстежує клавіатуру: вікно лишається там, де його поставили.
headset-note-mic-headset = Програми на ПК чують мікрофон шолома
headset-note-mic-pc = Програми на ПК чують мікрофон ПК
headset-note-mic-ask = Дозвіл на мікрофон спитає система
headset-note-mic-allowed = Доступ до мікрофона дозволено
headset-note-mic-denied = Немає доступу до мікрофона
headset-note-language = Мову меню змінено
headset-note-pc-forgotten = { $pc } прибрано зі сполучених ПК
headset-note-paired = Сполучено з { $pc }
headset-note-no-monitor-in-front = Перед вами немає монітора

## Що відповів ПК, коли запит не вдався

headset-failure-not-connected = Немає з'єднання з ПК
headset-failure-disconnected = З'єднання з ПК обірвалося
headset-failure-timed-out = ПК не відповідає
headset-failure-unsupported = ПК цього не вміє
headset-failure-not-allowed = Цьому шолому не дозволено
headset-failure-unknown-display = Такого екрана вже немає
headset-failure-limit = Досягнуто межі
headset-failure-bad-size = Розмір, якого ПК не робить або шолом не покаже
headset-failure-last-display = Останній монітор лишається
headset-failure-no-window = На ПК немає активного вікна
headset-failure-desktop = Стільниця ПК цього не зробила
headset-failure-encoder = Кодувальник ПК не запустився
headset-failure-capture = Зображення не знято
headset-failure-sound = Звук не перемкнувся
headset-failure-not-on-displays = Миша не на моніторах
headset-failure-no-such-profile = Такого профілю немає
headset-failure-bad-argument = Неправильне значення
headset-failure-other = Не вдалося

## Дата й 12-годинний годинник на долоні

headset-date-format = { $weekday }, { $day } { $month }
headset-weekday-0 = Нд
headset-weekday-1 = Пн
headset-weekday-2 = Вт
headset-weekday-3 = Ср
headset-weekday-4 = Чт
headset-weekday-5 = Пт
headset-weekday-6 = Сб
headset-month-0 = січ.
headset-month-1 = лют.
headset-month-2 = бер.
headset-month-3 = квіт.
headset-month-4 = трав.
headset-month-5 = черв.
headset-month-6 = лип.
headset-month-7 = серп.
headset-month-8 = вер.
headset-month-9 = жовт.
headset-month-10 = лист.
headset-month-11 = груд.
headset-time-12h =
    { $half ->
        [am] { $time } AM
       *[pm] { $time } PM
    }
