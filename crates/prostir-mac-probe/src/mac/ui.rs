//! The app's windows: plain alerts, and a small window that shows which check runs.
//! Everything here runs on the main thread. The texts are Ukrainian, for the person
//! who runs the probe; the report stays English.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy,
    NSBackingStoreType, NSControlStateValueOn, NSEventMask, NSFont, NSProgressIndicator, NSScreen,
    NSTextField, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSDate, NSDefaultRunLoopMode, NSObjectProtocol, NSString, NSURL};

use super::send;

/// The settings pages of the two permissions.
const SCREEN_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
const ACCESSIBILITY_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// What the first window asked for.
#[derive(Clone, Copy, Debug)]
pub struct Choice {
    pub save_video: bool,
    pub input: bool,
}

struct Progress {
    window: Retained<NSWindow>,
    label: Retained<NSTextField>,
    bar: Retained<NSProgressIndicator>,
}

pub struct Ui {
    mtm: MainThreadMarker,
    app: Retained<NSApplication>,
    /// Started from Terminal: the app takes the front from it by force.
    force: bool,
    progress: RefCell<Option<Progress>>,
}

/// Brings `app` to the front. A program started from Terminal has to take the front
/// by force (`force`); the app, opened by the person, asks as macOS 14 wants.
pub fn activate(app: &NSApplication, force: bool) {
    if force || !app.respondsToSelector(sel!(activate)) {
        #[allow(
            deprecated,
            reason = "the only call that brings a program started from Terminal to the \
                      front, and the only one before macOS 14"
        )]
        app.activateIgnoringOtherApps(true);
    } else {
        app.activate();
    }
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect {
        origin: CGPoint { x, y },
        size: CGSize {
            width: w,
            height: h,
        },
    }
}

impl Ui {
    /// The app, as a regular one (in the Dock, its windows in front); `force` when
    /// started from Terminal. `None` off the main thread.
    pub fn start(force: bool) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        app.finishLaunching();
        let ui = Self {
            mtm,
            app,
            force,
            progress: RefCell::new(None),
        };
        ui.bring_to_front();
        Some(ui)
    }

    fn bring_to_front(&self) {
        activate(&self.app, self.force);
    }

    /// Shows an alert and gives the index of the button pressed. The last button
    /// also answers Escape.
    fn alert(
        &self,
        message: &str,
        info: &str,
        buttons: &[&str],
        setup: impl Fn(&NSAlert),
    ) -> usize {
        let alert = NSAlert::new(self.mtm);
        alert.setMessageText(&ns(message));
        alert.setInformativeText(&ns(info));
        let count = buttons.len();
        for (i, title) in buttons.iter().enumerate() {
            let button = alert.addButtonWithTitle(&ns(title));
            if i + 1 == count && count > 1 {
                button.setKeyEquivalent(&ns("\u{1b}"));
            }
        }
        setup(&alert);
        self.bring_to_front();
        let response = alert.runModal();
        usize::try_from(response - NSAlertFirstButtonReturn).unwrap_or(usize::MAX)
    }

    /// The first window: what the program does, and whether to start. `None` when
    /// the person cancels.
    pub fn ask(&self) -> Option<Choice> {
        let checkbox = RefCell::new(None);
        let sent = if send::enabled() {
            "Наприкінці програма запитає, чи надіслати звіт автору Prostir. Надсилається \
             лише звіт (і відео, якщо його записано), і лише після натискання «Надіслати»."
        } else {
            "Звіт лишається на цьому Mac, програма його не надсилає."
        };
        let info = format!(
            "Програма перевірить, чи підходить цей Mac для Prostir, і запише звіт у теку \
             «Prostir Probe» у вашій домашній теці. Це триває до двох хвилин.\n\n\
             Програма нічого не встановлює і не записує ваш справжній екран: для перевірки \
             вона ненадовго створює власні віртуальні монітори. {sent} Крім того, у \
             локальну мережу виходить лише один пакет пошуку Prostir.\n\n\
             macOS попросить дозвіл «Запис екрана й системного звуку» (Screen & System \
             Audio Recording), а з позначкою внизу також «Доступність» (Accessibility). \
             Мишу й клавіатуру програма перевіряє лише у власному вікні: у ваших програмах \
             нічого не натискається і не друкується. macOS може також запитати доступ до \
             локальної мережі (його варто дозволити) і чи приймати вхідні з'єднання: \
             підходить будь-яка відповідь.\n\n\
             «Перевірити й записати відео» додатково збереже відео на 3 секунди. На ньому \
             лише порожній віртуальний монітор, який створює сама програма: шпалери (і, \
             можливо, рядок меню). Усі програми із запису виключено, тож ваш справжній \
             екран, вікна і файли на відео не потрапляють. \
             Відео можна переглянути перед надсиланням, і без натискання кнопки нічого не \
             надсилається."
        );
        let pressed = self.alert(
            "Перевірка Mac для Prostir",
            &info,
            &["Перевірити", "Перевірити й записати відео", "Скасувати"],
            |alert| {
                alert.setShowsSuppressionButton(true);
                if let Some(button) = alert.suppressionButton() {
                    button.setTitle(&ns(
                        "Також перевірити керування мишею й клавіатурою (потрібен ще один дозвіл)",
                    ));
                    button.setState(NSControlStateValueOn);
                    *checkbox.borrow_mut() = Some(button);
                }
            },
        );
        let input = checkbox
            .borrow()
            .as_ref()
            .is_some_and(|b| b.state() == NSControlStateValueOn);
        match pressed {
            0 => Some(Choice {
                save_video: false,
                input,
            }),
            1 => Some(Choice {
                save_video: true,
                input,
            }),
            _ => None,
        }
    }

    /// Screen Recording is missing (and Accessibility too, with `accessibility`):
    /// says what to turn on, offers to open its page in System Settings, or to check
    /// without it. Whether to go on with the checks that do not need it.
    pub fn missing_permissions(&self, accessibility: bool) -> bool {
        let mut list = String::from(
            "\n• «Запис екрана й системного звуку» (Screen & System Audio Recording; у \
             старіших macOS «Запис екрана», Screen Recording)",
        );
        if accessibility {
            list.push_str("\n• «Доступність» (Accessibility)");
        }
        let open_button = if accessibility {
            "кнопку «Відкрити» нижче (по одній для кожного дозволу)"
        } else {
            "«Відкрити Налаштування» нижче"
        };
        let mut info = format!(
            "Навіщо: запис екрана потрібен, щоб знімати порожні віртуальні монітори, які \
             програма сама створює для перевірки. Ваш справжній екран вона не записує. Без \
             цього дозволу половина перевірок не може відбутися.\n\n\
             Що зробити:\n\
             1. Натисніть {open_button}. Відкриється потрібна сторінка Системних \
             параметрів (System Settings), розділ «Конфіденційність і безпека» (Privacy & \
             Security).\n\
             2. Увімкніть Prostir Probe у списку:{list}\n\
             3. macOS може запропонувати «Вийти й відкрити знову» (Quit & Reopen): \
             натисніть цю кнопку. Якщо не запропонує, відкрийте Prostir Probe знову.\n\n\
             Програма використовує ці дозволи лише для перевірки: записує тільки власні \
             віртуальні монітори і керує тільки власним вікном.\n\n\
             «Перевірити без цього дозволу» перевірить усе, що можна без запису екрана; \
             звіт тоді буде неповний."
        );
        if accessibility {
            info.push_str(
                "\n\nДозвіл «Доступність» потрібен лише для перевірки миші й клавіатури: \
                 щоб його не давати, наступного разу зніміть позначку «Також перевірити \
                 керування мишею й клавіатурою».",
            );
        }
        let mut pages = vec![SCREEN_SETTINGS];
        let mut buttons = Vec::new();
        if accessibility {
            pages.push(ACCESSIBILITY_SETTINGS);
            buttons.push("Відкрити «Запис екрана»");
            buttons.push("Відкрити «Доступність»");
        } else {
            buttons.push("Відкрити Налаштування");
        }
        let without = buttons.len();
        buttons.push("Перевірити без цього дозволу");
        buttons.push("Закрити");
        let pressed = self.alert(
            "Увімкніть Prostir Probe у Налаштуваннях, потім відкрийте програму знову",
            &info,
            &buttons,
            |_| {},
        );
        if pressed == without {
            return true;
        }
        if let Some(page) = pages.get(pressed)
            && let Some(url) = NSURL::URLWithString(&ns(page))
        {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
        false
    }

    /// Shows the small window with the progress of `total` checks.
    pub fn show_progress(&self, total: usize) {
        // SAFETY: a window made with a valid frame, style and backing; it is kept
        // (not released when closed) as long as `Ui`.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(self.mtm),
                rect(0.0, 0.0, 460.0, 140.0),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(&ns("Prostir Probe"));
        let label = NSTextField::labelWithString(&ns("Підготовка"), self.mtm);
        label.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
        label.setFrame(rect(20.0, 100.0, 420.0, 22.0));
        let bar = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(self.mtm),
            rect(20.0, 76.0, 420.0, 20.0),
        );
        bar.setIndeterminate(false);
        bar.setMinValue(0.0);
        bar.setMaxValue(total as f64);
        bar.setDoubleValue(0.0);
        let hint = NSTextField::wrappingLabelWithString(
            &ns(
                "Ненадовго з'являтимуться додаткові монітори, а вказівник миші \
                 перескакуватиме й повертатиметься. Мишу й клавіатуру краще не чіпати, доки \
                 перевірка не скінчиться.",
            ),
            self.mtm,
        );
        hint.setFrame(rect(20.0, 12.0, 420.0, 56.0));
        if let Some(view) = window.contentView() {
            view.addSubview(&label);
            view.addSubview(&bar);
            view.addSubview(&hint);
        }
        window.center();
        window.makeKeyAndOrderFront(None);
        self.bring_to_front();
        *self.progress.borrow_mut() = Some(Progress { window, label, bar });
        self.pump();
    }

    /// Check `number` of `total`, named `name`, is starting.
    pub fn progress(&self, number: usize, total: usize, name: &str) {
        if let Some(p) = self.progress.borrow().as_ref() {
            p.label
                .setStringValue(&ns(&format!("Перевірка {number} з {total}: {name}")));
            p.bar.setDoubleValue((number - 1) as f64);
            p.window.displayIfNeeded();
        }
        self.pump();
    }

    pub fn hide_progress(&self) {
        if let Some(p) = self.progress.borrow_mut().take() {
            p.window.orderOut(None);
        }
    }

    /// Takes the app's events for a moment (or waits for them, 50 ms at most): the
    /// windows answer, and the main queue and the run loop's other sources are served
    /// as well.
    pub fn pump(&self) {
        let until = NSDate::dateWithTimeIntervalSinceNow(0.05);
        // SAFETY: a static of Foundation.
        let mode = unsafe { NSDefaultRunLoopMode };
        while let Some(event) = self.app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&until),
            mode,
            true,
        ) {
            self.app.sendEvent(&event);
        }
        self.app.updateWindows();
    }

    /// Puts the screen in order for the last window, which must land on the main
    /// display, never on a virtual one (a hung check may still hold one): the test
    /// window is closed, any window leaves full screen and goes, and the progress
    /// window is made key on the main display.
    fn tidy(&self) {
        super::input::forget_window();
        let progress = self.progress.borrow().as_ref().map(|p| p.window.clone());
        for window in &self.app.windows() {
            if progress.as_ref().is_some_and(|p| **p == *window) {
                continue;
            }
            if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
                window.toggleFullScreen(None);
                let start = Instant::now();
                while window.styleMask().contains(NSWindowStyleMask::FullScreen)
                    && start.elapsed() < Duration::from_secs(3)
                {
                    self.pump();
                }
            }
            window.orderOut(None);
        }
        if let (Some(window), Some(main)) = (progress, NSScreen::screens(self.mtm).iter().next()) {
            let screen = main.frame();
            let frame = window.frame();
            window.setFrameOrigin(CGPoint {
                x: screen.origin.x + (screen.size.width - frame.size.width) / 2.0,
                y: screen.origin.y + (screen.size.height - frame.size.height) / 2.0,
            });
            window.makeKeyAndOrderFront(None);
        }
        self.bring_to_front();
        self.pump();
    }

    /// Opens Finder with `paths` selected.
    fn reveal(&self, paths: &[&Path]) {
        let urls: Vec<_> = paths
            .iter()
            .map(|p| NSURL::fileURLWithPath(&ns(&p.to_string_lossy())))
            .collect();
        NSWorkspace::sharedWorkspace()
            .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
    }

    /// The last window: where the report is (or why it is not). When this build can
    /// send it, the person is asked first.
    pub fn done(&self, saved: &Result<PathBuf, String>, video: Option<&Path>) {
        self.tidy();
        let report = match saved {
            Ok(path) => path,
            Err(e) => {
                self.alert(
                    "Звіт не вдалося зберегти",
                    &format!("Причина: {e}"),
                    &["Закрити"],
                    |_| {},
                );
                return;
            }
        };
        if send::enabled() {
            self.offer_send(report, video);
            return;
        }
        let info = if video.is_some() {
            "Надішліть файл prostir-mac-probe-report.txt і відео prostir-mac-probe-video.mp4. \
             Вони лежать у теці «Prostir Probe» у вашій домашній теці."
        } else {
            "Надішліть файл prostir-mac-probe-report.txt. Він лежить у теці «Prostir Probe» \
             у вашій домашній теці."
        };
        let pressed = self.alert("Готово", info, &["Показати у Finder", "Закрити"], |_| {});
        if pressed == 0 {
            let mut paths = vec![report.as_path()];
            paths.extend(video);
            self.reveal(&paths);
        }
    }

    /// Asks whether to send the report (and the video) to the author of Prostir, sends
    /// it if so, and says how it went.
    fn offer_send(&self, report: &Path, video: Option<&Path>) {
        let package = send::Package::new(report, video);
        let what = if video.is_some() {
            "Відео триває 3 секунди і показує лише порожній віртуальний монітор, який \
             створила сама програма: шпалери (і, можливо, рядок меню). Усі програми із \
             запису виключено, тож ваш справжній екран, вікна і файли на відео не \
             потрапляють.\n\n\
             Переглянути перед надсиланням: «Показати, що буде надіслано» відкриє теку у \
             Finder; подвійне клацання по файлу prostir-mac-probe-video.mp4 відкриє відео \
             у QuickTime Player.\n\n\
             «Надіслати звіт і відео» надішле звіт (prostir-mac-probe-report.txt) і відео \
             разом в одному файлі prostir-mac-probe.zip. «Надіслати лише звіт» надішле \
             тільки звіт, без відео. Більше нічого не надсилається, і без натискання \
             однієї з цих кнопок не надсилається нічого."
        } else {
            "Буде надіслано лише звіт (prostir-mac-probe-report.txt). Більше нічого не \
             надсилається, і без натискання «Надіслати» не надсилається нічого."
        };
        let buttons: &[&str] = if video.is_some() {
            &[
                "Надіслати звіт і відео",
                "Надіслати лише звіт",
                "Показати, що буде надіслано",
                "Не надсилати",
            ]
        } else {
            &["Надіслати", "Показати, що буде надіслано", "Не надсилати"]
        };
        let show = buttons.len() - 2;
        let last = buttons.len() - 1;
        let info = format!(
            "{what}\n\nУ звіті є версія macOS, модель Mac, процесор, пам'ять, монітори і \
             результати перевірок. Особистих даних у ньому немає: ні імені комп'ютера, ні \
             імені користувача, ні серійного номера, ні назв ваших вікон чи програм.\n\n\
             Звіт у будь-якому разі лишається в теці «Prostir Probe» у вашій домашній теці."
        );
        let package = loop {
            let pressed = self.alert(
                "Надіслати звіт автору Prostir?",
                &info,
                buttons,
                // Return must not send: only a click on a sending button does. Return
                // answers «Не надсилати» instead.
                |alert| {
                    let buttons = alert.buttons();
                    for (i, button) in buttons.iter().enumerate() {
                        if i == 0 {
                            button.setKeyEquivalent(&ns(""));
                        } else if i == last {
                            button.setKeyEquivalent(&ns("\r"));
                        }
                    }
                },
            );
            match pressed {
                0 => break package,
                1 if video.is_some() => break send::Package::new(report, None),
                p if p == show => {
                    let paths: Vec<&Path> = package.files.iter().map(PathBuf::as_path).collect();
                    self.reveal(&paths);
                }
                _ => {
                    let pressed = self.alert(
                        "Звіт не надіслано",
                        "Звіт лежить у теці «Prostir Probe» у вашій домашній теці.",
                        &["Показати у Finder", "Закрити"],
                        |_| {},
                    );
                    if pressed == 0 {
                        self.reveal(&[report]);
                    }
                    return;
                }
            }
        };
        self.sending();
        let outcome = send::send_pumped(&package, &|| self.pump());
        self.hide_progress();
        match outcome {
            Ok(path) => {
                let pressed = self.alert(
                    "Звіт надіслано, дякуємо",
                    "Копія лишається в теці «Prostir Probe» у \
                     вашій домашній теці.",
                    &["Показати у Finder", "Закрити"],
                    |_| {},
                );
                if pressed == 0 {
                    self.reveal(&[path.as_path()]);
                }
            }
            Err((left, failure)) => {
                let file = left.as_deref().unwrap_or(report);
                let name = file
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                let pressed = self.alert(
                    "Звіт не вдалося надіслати",
                    &format!(
                        "Причина: {}.\n\nФайл {name} лежить у теці «Prostir Probe» у вашій \
                         домашній теці. Його можна надіслати будь-яким месенджером тому, хто \
                         поділився з вами цією програмою.",
                        failure.uk()
                    ),
                    &["Показати у Finder", "Закрити"],
                    |_| {},
                );
                if pressed == 0 {
                    self.reveal(&[file]);
                }
            }
        }
    }

    /// The progress window says that the report is being sent.
    fn sending(&self) {
        if let Some(p) = self.progress.borrow().as_ref() {
            p.label.setStringValue(&ns("Надсилання..."));
            p.bar.setIndeterminate(true);
            // SAFETY: no sender is needed.
            unsafe { p.bar.startAnimation(None) };
            p.window.makeKeyAndOrderFront(None);
            p.window.displayIfNeeded();
        }
        self.pump();
    }
}
