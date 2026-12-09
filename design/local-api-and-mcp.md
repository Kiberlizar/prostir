# Локальний API, `prostir ctl`, D-Bus, MCP

Стан: працює в `dev/0.2.0`, зокрема розстановка з ПК; на Windows іменований канал після 0.2.0. Контракт для клієнтів: `LOCAL-API.md`; типи в крейті `prostir-api`, спільні для служби й клієнтів, JSON закріплено тестами.

## Рішено

### Транспорт і доступ
- Сеансова шина D-Bus: ім'я `io.github.prostir_app.Prostir`, об'єкт `/io/github/prostir_app/Prostir`, інтерфейс `io.github.prostir_app.Prostir1`, помилки `...Prostir1.Error.<Name>`. Несумісна зміна додає `Prostir2` поруч. Власний домен колись: нове ім'я шини, старе лишається другим до наступної великої версії.
- Доступ: лише програми того самого користувача (сеансова шина); та сама довіра, що й у значка трею (бачить і код сполучення). Людина за ПК діє з усіма правами; окремої перевірки на запит нема.
- Windows: той самий JSON іменованим каналом `\\.\pipe\prostir-<SID>`, один об'єкт на рядок.
- Без активації через D-Bus: коли Prostir не працює, виклик одразу дає `ServiceUnknown`; запускає `prostir`. На шині Prostir лише поки щось треба (сплячий режим тримає лише сокети systemd чи сторожа); іде через 10 с після того, як нічого не треба. Шина зникла: Prostir бере ім'я знову (1 с, далі вдвічі до хвилини).

### Методи, сигнали, порядок
- `Call(request_json) → answer_json` (будь-який запит, до 64 КіБ; вікно й `ctl` ходять так), `GetState → (revision, state_json)`, типізовані методи для гарячих клавіш і скриптів (команди шолому, профілі, монітори, якість, сполучення, `SetInput` тощо), властивості `Version`, `StateVersion`.
- Сигнали: `StateChanged(revision, state_json)` (увесь стан, ніколи дельта, до 10 на секунду), `HeadsetConnected(headset, name, via)` (`wifi`/`usb`), `HeadsetDisconnected(headset, reason)`, `HeadsetWorn`.
- Порядок: відповідь іде після `StateChanged`, що показує зміну; ревізії рахуються з 1 після кожного старту.
- Тайм-аути: команда шолому чекає до 30 с (`TimedOut`); `ctl` і вікно чекають 35 с; `busctl` і `gdbus` потребують `--timeout=35`.

### `prostir ctl`
- Команди: `status`, `watch` (рядок на зміну), `recenter|lineup|showmouse|reset`, `profile` (і `rename`), `cinema|focus|follow|mic|nolimits|lock on|off`, `preset`, `curve`, `distance МЕТРИ`, `place ID [YAW PITCH] [distance] [width] [pc] [seen]`, `monitor list|add|remove|retry|primary`, `screen show|hide`, `screenshot ID`, `quality|sharp|codec`, `sound headset|pc`, `pair`, `headsets|forget`, `input on|off ШОЛОМ`, `autostart`, `count`, `settings`, `quit`.
- `--json`: один об'єкт (відповідь, стан, список) або `{"error": NAME, "text": ...}`. Коди виходу: 0 зроблено, 1 не вийшло, 2 Prostir не працює чи нема шолома, 3 нема відповіді вчасно, 64 хибні аргументи. `ctl status` Prostir не запускає.

### MCP (`prostir mcp`)
- Тонка обгортка над локальним API, не новий інтерфейс: кожен інструмент це один `Call` чи `GetState` з тими самими відповідями й помилками. Що вміє `ctl`, те вміє MCP; нове в службі лише запит `screenshot`.
- Окремий процес, stdio, JSON-RPC 2.0 рядками; власний JSON-RPC без `rmcp` (без tokio, schemars, макросів; кількасот рядків поверх `serde_json`). Версії MCP `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`; іншій відповідає найновішою. У stdout лише протокол, журнал у stderr.
- До Prostir через той самий `CtlClient` (D-Bus), з'єднання ліниве, відновлюється після обриву. stdin читає окремий потік: не JSON дає `-32700`, і читання йде далі; `ping` відповідає одразу; `notifications/cancelled` зупиняє `wait_for_state`; з `progressToken` чекання шле прогрес раз на секунду.
- Помилки: відмова Prostir, `NotRunning`, `TimedOut`, `BadArgument` це результат з `isError: true` і `{"error", "text"}`, як `ctl --json`; помилки JSON-RPC лише для поламаного протоколу. Коли Prostir не працює, усе дає `NotRunning`, а запускає лише інструмент `start` (як `prostir`: сторож чи systemd, інакше `systemd-run --user`; без сесії й без systemd з поясненням).
- Інструменти: стан і монітори (`get_state`, `list_monitors`, `add_monitor`, `remove_monitor`, `retry_monitor`, `set_primary`, `place_monitor`, `set_scale`, `show_pc_display`), команди шолому, профілі й режими, якість, кодек, `set_sharp`, звук, сполучення й забування, `autostart`, `quit`; `call` (будь-який запит, зокрема новіший за цей MCP); `screenshot_monitor`; `wait_for_state` (умова на JSON Pointer: `equals`, `contains` рекурсивно, `exists`; тайм-аут 10 с, до 50; дивиться `GetState`, прокидається на `StateChanged` і раз на секунду сам).
- Знімок: запит `screenshot` з `id` (монітор чи панель вікна) → `path` PNG у «Зображення/Prostir» і `whole` (стільниця зняла лише весь стіл). KDE: Spectacle або, поки монітор іде в шолом, декодований свіжий ключовий кадр потоку; Hyprland `grim -o`. До 20 с. MCP віддає `image/png` base64 і без `keep` видаляє файл; читає лише звичайний `.png` у своїй теці, що починається як PNG. Понад 5 МБ не шле, лише шлях.
- Безпека: лише той самий користувач, без мережевого порту. `quit`, `forget_*`, `autostart` з `destructiveHint`, читання з `readOnlyHint` (знімок ні); схеми закриті (`additionalProperties: false`). Що бачить клієнт MCP, бачить і модель за ним: стан містить код сполучення, поки він показаний, а знімок на KDE без потоку показує всю стільницю. Це сказано в описах інструментів і в `LOCAL-API.md`.
- Тести: модульні з фальшивим `CtlClient`; e2e через stdio з фальшивою стільницею; руками на KDE (додати монітор, дочекатись `running`, зняти).
- Відстань розстановки в метрах: `ctl distance МЕТРИ`, `place`; окремої команди «Ближче/Далі» нема.
- Трафік на монітор (Мбіт/с, кадри на секунду, ключові) у `ctl status` і локальному API входить у 0.2.0 як частина діагностики (`video-pipeline.md`, #206).
- Відкладено: ресурси й підписки MCP (`wait_for_state` покриває потребу); зменшення великих знімків; скасування перериває лише `wait_for_state`, команда шолому чи знімок доходять до кінця без відповіді.
