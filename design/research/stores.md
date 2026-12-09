# Сім'ї шоломів і магазини

Позначки впевненості: [В] офіційне джерело, [С] вторинне, [Н] низька. Перед публікацією звіряти на офіційних сторінках.

## Рішено
- Quest: Meta Horizon Store; 0.2.0 виходить оновленням того самого застосунку (більший `versionCode`, той самий релізний ключ).
- Інші магазини після 0.2.0, з короткою нотаткою з порядком (Google Play для Android XR, Pico Store, VIVEPORT): для кожного вимоги, завантаження з CI, перевірка покупки (своя реалізація поруч із `MetaStore` і `NoStore`, окремий прапорець збірки), перевірка на справжньому шоломі.
- SideQuest не використовується.
- Steam не використовується: шоломи до ПК і Steam Frame отримують програму з сайту.
- Google Play поки ні: APK з GitHub і сайту. Play стане потрібним разом із програмою для телефона.
- Apple App Store і Microsoft Store не використовуються (App Store через умови щодо GPL, Microsoft Store не в 0.2.0), тож їхнє завантаження з CI не звіряється, доки до них не дійде.
- Відкрите тестування Android-шоломів: GitHub Releases з інструкцією встановлення на кожен шолом, звіти в Discussions з шаблоном (шолом, система, що працює); у 0.2.0 інші Android-шоломи «експериментально».
- Android XR закладено в маніфест одразу (`android.software.xr.api.openxr`, режим кімнати через `xrEnumerateEnvironmentBlendModes`).

## Сім'ї шоломів
| Сім'я | ОС і рантайм | OpenXR APK | Магазини | Кімната (passthrough) | Впевн. |
|---|---|---|---|---|---|
| Meta Quest 3, 3S | Horizon OS (Android), OpenXR | так | Horizon Store, sideload | кольоровий, `XR_FB_passthrough`, OPAQUE, шар під проєкцією | В |
| Quest 2, Quest Pro | Horizon OS | так | ті самі | Quest 2 чорно-білий, Pro кольоровий | С |
| Pico 4, 4 Ultra, Neo 3 | Pico OS (Android), OpenXR 1.1 | так | Pico Store (глобальний і китайський), sideload | кольоровий; `XR_FB_passthrough` чи `ALPHA_BLEND` (конфліктують, обрати один) | С |
| Pico Project Swan, Pico OS 6 | OpenXR, WebXR, Android | заявлено | Pico Store | не знайдено | С |
| HTC Vive Focus 3, XR Elite, Focus Vision | Wave OS (Android), OpenXR | так | VIVEPORT («Mobile») | кольоровий, `XR_HTC_passthrough` | С |
| Samsung Galaxy XR | Android XR, OpenXR 1.1 + `XR_ANDROID_*` | так | Google Play (трек Android XR); APK з браузера | `ALPHA_BLEND`, `XR_ANDROID_passthrough_camera_state` | В |
| XREAL Aura | Android XR, дротові окуляри | заявлено | Google Play | оптичне скло, ADDITIVE (чорне прозоре) | В |
| Apple Vision Pro | visionOS | ні (не OpenXR) | App Store | через API visionOS | С; не підтримується |
| Valve Steam Frame | SteamOS (ARM64, Snapdragon 8 Gen 3); Android через шар Lepton | власна збірка Linux ARM | Steam; sideload APK у режимі Desktop | є, метод не знайдено | С |
| Valve Index, PSVR2 (адаптер), Bigscreen Beyond 2, Varjo, Pimax | SteamVR чи свої рантайми на ПК | OpenXR на ПК | Steam | Index, PSVR2, Beyond: нема чи не знайдено; Varjo є | С-Н |
| Lynx R1 | Lynx OS (Android 10), OpenXR | так | лише sideload | кольоровий | С |
| Play For Dream MR | Dream OS (Android) | імовірно | свій магазин | не знайдено | С |

## Магазини
| Магазин | Завантаження з CI | Тестові канали | Примітки |
|---|---|---|---|
| Meta Horizon Store | `ovr-platform-util upload-quest-build` (Linux експериментально) | release channels alpha і beta до 200 (до 2500) людей | перевірка VRC; APK до 1 ГБ, OBB 4 ГБ |
| Google Play | Developer API v3 (сервісний акаунт) | новий особистий акаунт: закрите тестування 12 людей 14 днів поспіль | трек Android XR |
| Pico Store | не знайдено (веб-консоль) | Pico Lab за посиланням, чинність не підтверджено | маршрути Китай і глобальний; угода для запуску |
| VIVEPORT | CLI у консолі [Н] | Test Users (бета) [С] | |
| Steam | `steamcmd`, акаунт зі Steam Guard | | не використовується |
| Apple App Store | не перевірено; потрібна macOS | | умови App Store конфліктують з GPL (позиція FSF) |
| Microsoft Store | не перевірено | | лише для програми на ПК |
| itch.io | `butler` | | `.apk` іноді зберігається як `.zip` |
| F-Droid | ні: збірка з сирців на їхньому боці через fdroiddata | | лише вільне ПЗ і вільний toolchain |

## Висновки
- Google Play для Android XR не обов'язковий: Galaxy XR ставить APK з браузера без режиму розробника [В]. Пристроїв Android XR поки мало.
- Акаунт Play потрібен, коли буде одна з умов: попит людей з Galaxy XR чи Aura; перевірка розробників Google пошириться на XR; потрібна автоматична доставка оновлень. Закрите тестування 12 людей на 14 днів треба починати заздалегідь.
- Ризик для «лише APK у GitHub Releases»: Google вводить перевірку розробників на сертифікованих Android-пристроях, спершу в кількох країнах, далі всюди. Обмежений акаунт дозволяє до 20 пристроїв; ADB лишається. Чи стосується це XR і Pico OS, невідомо.
- Спільний канал тестування: APK у GitHub Releases з інструкцією на шолом: Quest (магазин Meta), Pico (режим розробника й adb), Vive Focus Vision («Allow unknown apps» і файловий менеджер), Galaxy XR (браузер).
- Pico: офіційного приватного тестового каналу не знайдено; до відповіді від Pico лише sideload.
- Режим кімнати на будь-якому шоломі: `xrEnumerateEnvironmentBlendModes` → ADDITIVE (оптичне скло, фон чорний) → `ALPHA_BLEND` (альфа 0, на Android XR чекати камеру) → `XR_FB_passthrough` (OPAQUE, шар під проєкцією) → `XR_HTC_passthrough` → нейтральний фон.

## Відкрито
- Pico Lab, умови угоди Pico щодо GPL, гайд VIVEPORT, режими змішування на Pico і Galaxy XR, вплив перевірки розробників Google на sideload на XR і Pico OS 6. Відкрито, потрібне залізо: #298.
- Steam Frame: рантайм OpenXR і його розширення, програми не зі Steam, декодер на Linux ARM, Quest-APK через Lepton. Відкрито, потрібне залізо: #303.
