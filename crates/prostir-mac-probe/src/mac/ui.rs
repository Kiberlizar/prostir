//! The app's windows: plain alerts, and a small window that shows which check runs.
//! Everything here runs on the main thread. The texts are Ukrainian, for the person
//! who runs the probe; the report stays English.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy,
    NSBackingStoreType, NSControlStateValueOn, NSEventMask, NSFont, NSProgressIndicator,
    NSTextField, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSDate, NSDefaultRunLoopMode, NSObjectProtocol, NSString, NSURL};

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
    progress: RefCell<Option<Progress>>,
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
    /// The app, as a regular one (in the Dock, its windows in front). `None` off the
    /// main thread.
    pub fn start() -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        app.finishLaunching();
        let ui = Self {
            mtm,
            app,
            progress: RefCell::new(None),
        };
        ui.bring_to_front();
        Some(ui)
    }

    fn bring_to_front(&self) {
        // `activate` is macOS 14's; before it, the older call does the same.
        if self.app.respondsToSelector(sel!(activate)) {
            self.app.activate();
        } else {
            #[allow(deprecated)]
            self.app.activateIgnoringOtherApps(true);
        }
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
        let pressed = self.alert(
            "Перевірка Mac для Prostir",
            "Програма перевірить, чи підходить цей Mac для Prostir, і запише звіт у теку \
             «Prostir Probe» у вашій домашній теці. Це триває до двох хвилин.\n\n\
             Програма нічого не встановлює і не записує ваш справжній екран: для перевірки \
             вона ненадовго створює власні віртуальні монітори. Нічого про цей Mac нікуди \
             не надсилається. У локальну мережу виходить лише один пакет пошуку Prostir.\n\n\
             macOS попросить дозвіл на запис екрана, а з позначкою внизу також дозвіл \
             «Універсальний доступ». Мишу й клавіатуру програма перевіряє лише у власному \
             вікні: у ваших програмах нічого не натискається і не друкується. Також macOS \
             може запитати доступ до локальної мережі.\n\n\
             «Перевірити й записати відео» додатково збереже 3 секунди відео порожнього \
             віртуального монітора: на ньому видно лише рядок меню і шпалери.",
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

    /// A permission is missing: says which to turn on, offers to open its page in
    /// System Settings, and the program ends.
    pub fn missing_permissions(&self, screen: bool, accessibility: bool) {
        let mut list = String::new();
        if screen {
            list.push_str("\n• «Запис екрана»");
        }
        if accessibility {
            list.push_str("\n• «Універсальний доступ»");
        }
        let info = format!(
            "У Налаштуваннях, розділ «Конфіденційність і безпека», увімкніть Prostir Probe \
             у списку:{list}\n\n\
             Програма використовує ці дозволи лише для перевірки: записує тільки власні \
             віртуальні монітори і керує тільки власним вікном."
        );
        let mut pages = Vec::new();
        let mut buttons = Vec::new();
        if screen && accessibility {
            pages.push(SCREEN_SETTINGS);
            buttons.push("Відкрити «Запис екрана»");
            pages.push(ACCESSIBILITY_SETTINGS);
            buttons.push("Відкрити «Універсальний доступ»");
        } else {
            pages.push(if screen {
                SCREEN_SETTINGS
            } else {
                ACCESSIBILITY_SETTINGS
            });
            buttons.push("Відкрити Налаштування");
        }
        buttons.push("Закрити");
        let pressed = self.alert(
            "Увімкніть Prostir Probe у Налаштуваннях, потім відкрийте програму знову",
            &info,
            &buttons,
            |_| {},
        );
        if let Some(page) = pages.get(pressed)
            && let Some(url) = NSURL::URLWithString(&ns(page))
        {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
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

    /// The last window: where the report is (or why it is not).
    pub fn done(&self, saved: &Result<PathBuf, String>, video: Option<&Path>) {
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
        let info = if video.is_some() {
            "Надішліть файл prostir-mac-probe-report.txt і відео prostir-mac-probe-video.h265. \
             Вони лежать у теці «Prostir Probe» у вашій домашній теці."
        } else {
            "Надішліть файл prostir-mac-probe-report.txt. Він лежить у теці «Prostir Probe» \
             у вашій домашній теці."
        };
        let pressed = self.alert("Готово", info, &["Показати у Finder", "Закрити"], |_| {});
        if pressed == 0 {
            let mut urls = vec![NSURL::fileURLWithPath(&ns(&report.to_string_lossy()))];
            if let Some(video) = video {
                urls.push(NSURL::fileURLWithPath(&ns(&video.to_string_lossy())));
            }
            NSWorkspace::sharedWorkspace()
                .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
        }
    }
}
