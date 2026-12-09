# Стільниці Linux

Стан: KDE Plasma, Hyprland, Sway і GNOME працюють у `dev/0.2.0`; Wayfire і labwc у 0.2.0, задум ще не написано; niri, X11, mangowm після 0.2.0; river і dwl не підтримуються.

## Рішено

### Загальне правило
- Модуль стільниці можливий лише там, де стільниця сама вміє створювати віртуальні виходи. Свого композитора чи драйвера на Linux не робимо.
- Монітор Prostir це справжній вихід композитора: вікна, панелі й миша поводяться з ним як із під'єднаним екраном.
- Контракт платформи `Desktop` (`platform/contract.rs`) однаковий для всіх; що стільниця не вміє, видно в `DesktopCaps` (сірі перемикачі з причиною в шоломі).
- Вибір стільниці (`linux/desktop.rs`): Hyprland (якщо сокет відповідає), Sway (`SWAYSOCK` і відповідь `GET_VERSION`), GNOME (на шині сеансу зайняті імена `org.gnome.Mutter.ScreenCast` і `.DisplayConfig`), KDE останнім (деякі сеанси Sway ставлять `XDG_CURRENT_DESKTOP=KDE`). `XDG_CURRENT_DESKTOP` лише для журналу.
- Непідтримувана стільниця отримує чесне повідомлення, а не спробу як KDE (`packaging.md`, «Перевірка середовища на старті»).
- Сторінка документації «Робочі столи»: що підтримано, що ні й чому, чого бракує в стільниці.

### Таблиця підтримки
| Стільниця | Стан | Створення монітора | Розстановка | Захоплення | Курсор шаром | Введення | Вікна й фокус | Мінімум |
|---|---|---|---|---|---|---|---|---|
| KDE Plasma | працює | віртуальні виходи KWin | KScreen / `kde_output` | `zkde_screencast_unstable_v1` (PipeWire) | так | портал RemoteDesktop (діалог один раз) | так | Plasma 6.x; 6.0-6.7 потребують ярлика |
| Hyprland | працює | IPC `output create headless` | IPC (правила Lua чи keyword) | `wlr-screencopy` | залежить від версії | віртуальні миша й клавіатура wlroots | так (IPC, socket2) | старі й нові форми команд розпізнаються |
| Sway | працює | IPC `create_output` (`HEADLESS-N`) | IPC `output … position/scale` | `wlr-screencopy` | 1.11+ (`ext-image-copy-capture`); 1.10 у кадрі | `zwlr_virtual_pointer`, `zwp_virtual_keyboard` | так (`GET_TREE`, `[con_id=N]`) | 1.10+; 1.9 без гарантій |
| GNOME | працює | D-Bus Mutter `ScreenCast.RecordVirtual` | `DisplayConfig.ApplyMonitorsConfig` (метод 1) | PipeWire (той самий споживач, що KDE) | так (`RecordMonitor`, `cursor-mode` 2) | libei через `RemoteDesktop.ConnectToEIS`, без діалогу | ні (потрібне розширення Shell) | Mutter 46+ (Ubuntu 24.04), лише Wayland |
| Wayfire | у 0.2.0 | IPC `wayfire/create-headless-output` (0.9.0+) | `wlr-output-management` | `ext-image-copy-capture` (0.11.0+) чи `wlr-screencopy` | як Sway | wlroots | не досліджено | 0.9.0 |
| labwc | у 0.2.0 | дія `VirtualOutputAdd/Remove` (0.7.0+) через прив'язку клавіші | `wlr-output-management` | `ext-image-copy-capture` (0.9.0+) чи `wlr-screencopy` | як Sway | wlroots | не досліджено | 0.7.0 |
| niri | після злиття niri-wm/niri#3800 | IPC з PR #3800 | IPC з PR | `ext-image-copy-capture` | | | | звичайний niri: чесне повідомлення з посиланням |
| X11 (i3, bspwm, XFCE, Cinnamon…) | після 0.2.0, одним модулем | xrandr; де драйвер не вміє, модуль ядра evdi | xrandr | через процесор | | | | |
| mangowm | кандидат | `mmsg -d create_virtual_output` | | | | | | |
| river, dwl, COSMIC, driftwm | не вміють створювати виходи | `../research/upstream.md` | | | | | | |

### KDE Plasma
- KWin до 6.7 включно дає `zkde_screencast_unstable_v1` лише програмі, чий ярлик `.desktop` у кеші ksycoca має перший токен `Exec`, рівний шляху процесу (`/proc/<pid>/exe`), і рядок `X-KDE-Wayland-Interfaces=zkde_screencast_unstable_v1`. З 6.8 цієї перевірки нема, обмежено лише Flatpak, Snap і security-context.
- Тому ярлик у кожному пакеті перелічує інтерфейс і називає справжню програму (у Nix прихований запис для розгорнутої програми, не обгортки). Збірка з сирців: `scripts/install-kde-shortcut.sh`. Якщо KWin усе одно відмовляє, вікно налаштувань, трей і шолом кажуть, що зробити.
- Віртуальні виходи в тестовому режимі `--virtual` лише з Plasma 6.5.
- Масштаб монітора змінюється на місці (100-200 % кроком 25).

### Hyprland
- Модуль говорить IPC Hyprland; спільне з wlroots (`screencopy.rs`, `pointer.rs`, `WlrOutput`, `Kept`, `Head`) лежить у `linux/wlroots/`.
- Масштаби лише ті, що дають цілі логічні пікселі (2560x1440: 125 % чи 200 %, не 150 %).
- Hyprland малює курсор безголового виходу програмно, тому окремий шар курсора залежить від версії.
- Hyprland з aquamarine у контейнері потребує пристрою KMS (`vkms`); старий Hyprland на wlroots стартує безголово.

### Sway
- Будова: `linux/wlroots/` (спільне), `linux/sway/` (`ipc.rs` свій клієнт i3-ipc без крейта `swayipc`, `mod.rs`, `windows.rs`, `owned.rs`).
- Новий монітор: `create_output`, нове ім'я шукається різницею `GET_OUTPUTS` (опитування 50 мс до 1 с), ім'я одразу пишеться в пам'ять і файл `$XDG_RUNTIME_DIR/prostir/sway-outputs` (рядок із шляхом `SWAYSOCK` і імена). Далі одна команда `output <ім'я> mode … position … scale …` і перевірка через `GET_OUTPUTS` (відповідь `success` ще не означає застосування).
- Розстановка: усі зміни одним `RUN_COMMAND` через `;`, перевірка місць до 500 мс. Прибирання: `output <ім'я> unplug`; вікна Sway переносить сам.
- `swaymsg reload` скидає налаштування виходів: потік подій бачить `workspace` зі `change: "reload"`, через 200 мс правила з `Kept` надсилаються знову.
- Після аварії наступний старт прибирає свої виходи за файлом (лише для того самого `SWAYSOCK`); чужі `HEADLESS-N` (wayvnc, Sunshine) не чіпаються.
- Sway виходить (`shutdown`): Prostir закінчує сесію шолома з `Goodbye` і виходить; сокет systemd запустить його після наступного входу.
- Курсор шаром лише без `WLR_NO_HARDWARE_CURSORS=1` (інакше два курсори).
- Головного монітора й «де миша» (`NotOnDisplays`) на Sway нема. Розстановка через IPC, `wlr-output-management` разом із Wayfire.
- Автозапуск: Sway не виконує XDG autostart; потрібні змінні Sway в systemd користувача (`50-systemd-user.conf` дистрибутивів), інакше підказка додати `exec prostir serve`.

### GNOME
- Приватні D-Bus API Mutter (`ScreenCast`, `RemoteDesktop`, `DisplayConfig`) відкриті будь-якій звичайній (не Flatpak) програмі сеансу в Mutter 46-51; без розширень і діалогів, але GNOME показує значок показу екрана в панелі.
- Одне з'єднання D-Bus на все життя стільниці (сеанс належить з'єднанню). З'єднання зникло: Mutter сам прибирає всі сеанси Prostir.
- Один сеанс ScreenCast на монітор. Монітор з'являється, лише коли споживач PipeWire узгодив розмір: тримач розміру (`pipewire/hold.rs`) пропонує рівно `w x h`, інакше Mutter дасть 1280x720. Ім'я `Meta-N` знаходиться різницею `GetCurrentState`; очікування події з тайм-аутом 3 с.
- Розстановка: повна конфігурація (усі логічні монітори) методом 1 (тимчасово), бо метод 2 пише монітори Prostir у `monitors.xml`. Правила Mutter (від 0,0, без перекриттів, кожен торкається сусіда, рівно один головний) перевіряються в Rust до виклику. Монітор Prostir ніколи не пропускається в конфігурації: Mutter 49.8 від цього падає.
- Масштаби лише ті, що Mutter дає для режиму (`scales_for`), застосовуються на місці. Головний монітор задає Prostir; панель GNOME іде за ним.
- Спільний споживач PipeWire лежить у `linux/pipewire/`.
- Блокування екрана закриває всі сеанси: шолом показує монітори на паузі (`Paused`, «ПК заблоковано»), після розблокування вони повертаються на місця; вікна лишаються на фізичних екранах.
- «Зупинити» в панелі GNOME це воля людини: сесія шолома закінчується з `Goodbye` і причиною, монітори самі не відновлюються. Вихід із сеансу GNOME: як Sway.
- Вікон, фокуса, активного монітора, положення миші без розширення GNOME Shell нема (`Introspect` і `Screenshot` відкриті лише порталу). Знімок береться з власного потоку монітора.
- Mutter 46 закриває кожну сесію `RecordMonitor` на кожен `ApplyMonitorsConfig`: Prostir записує фізичний екран знову.
- Портал ScreenCast для моніторів не використовується (питає людину, розміру VIRTUAL не задає).

### Wayfire і labwc
- Спільний бекенд wlroots (`wlr-output-management`, захоплення, віртуальні миша й клавіатура, `wlroots/heads.rs`); своє лише створення монітора. Змін у самих проєктах не потрібно.
- Wayfire: запит `{"method": "wayfire/create-headless-output", "data": {"width", "height"}}` у сокет `$WAYFIRE_SOCKET`, відповідь з іменем `HEADLESS-N`; частоти в запиті нема, далі режим `WxH@Hz` через `wlr-output-management`. Плагіни `ipc` і `ipc-rules` не типові: підказка, як увімкнути.
- labwc: IPC нема й не буде. Prostir пропонує прив'язку в `rc.xml` на рідкісну клавішу (`XF86Launch5` для `VirtualOutputAdd output_name="Prostir-1"` тощо) і натискає її віртуальною клавіатурою; прив'язки шукаються за символом, не кодом. Шлях крихкий. Важливо для Raspberry Pi OS, де labwc типова стільниця.

### Як перевіряється
- Контейнери podman (`tests/env-matrix/`, безголовий композитор, `prostir-probe`, x264): KWin 6.7.6 (Fedora 43) і 6.8.3 (Arch); Sway 1.10.1 (Debian 13), 1.11 (Fedora 43), 1.12 (Arch); Mutter 46, 48, 49.8, 51. KWin 6 потребує вузла DRM (`ENVMATRIX_RENDER_NODE=1`), програмного GL досить.
- GNOME 46 у VM (Ubuntu 24.04): 0 чорних моніторів з 81.
- Руками: вкладений Sway у вікні, живий Sway з TTY перед релізом; безголовий Mutter в окремій шині D-Bus для перевірки DMA-BUF і VA-API.
- Найстаріша система для збірки: Ubuntu 24.04 (GStreamer 1.24); Debian 12 не збирається (GStreamer 1.22).

## Відкрито
- Wayfire і labwc: нотатка задуму; labwc спершу перевірити руками на 0.20.3 і 0.9.x.
- niri: IPC у PR #3800 ще може змінитися.
- GNOME: чи падає Mutter 50 і 51, коли людина вимикає монітор Prostir у Налаштуваннях (49.8 падає); DMA-BUF і NVIDIA на справжній відеокарті; чи значок у панелі один на всі сеанси; фізичний режим розстановки на Mutter до 50 без дробового масштабу; формат картинки курсора Mutter.
- GNOME 46: нерухомий екран без першого кадру (кадр без буфера Mutter відкидається без повтору); описати в README чи на сайті.
- Розширення GNOME Shell (вікна, фокус, положення миші) після 0.2.0; режим `modes` Mutter 50 і `PipeWireStreamAddedV2` як точки розширення.
- Sway: версія в Ubuntu 24.04; чи є `SWAYSOCK` у `50-systemd-user.conf`; kanshi із зайвим виходом; чи забирає новий вихід фокус клавіатури; «де миша» із сесій курсора.
- Екран ПК без EDID (вкладений Sway `WL-1`, проектори) стоїть у шоломі неправильно (`../bugs.md`).
- KDE Plasma 5.27 і 6.0-6.4 на живій сесії не перевірені; мінімальна версія Plasma в README.
