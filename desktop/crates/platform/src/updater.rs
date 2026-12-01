use gpui::{App, MenuItem};

#[cfg(target_os = "macos")]
gpui::actions!(
    desktop_updater,
    [
        #[action(no_json)]
        CheckForUpdates
    ]
);

pub fn start(cx: &mut App) {
    #[cfg(target_os = "macos")]
    match macos::Controller::start() {
        Ok(Some(controller)) => {
            cx.set_global(controller);
            cx.on_action(|_: &CheckForUpdates, cx| {
                cx.defer(|cx| cx.global::<macos::Controller>().check());
            });
        }
        Ok(None) => {}
        Err(error) => eprintln!("Cannot start Check for Updates: {error}"),
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}

pub fn menu_item(cx: &App) -> Option<MenuItem> {
    #[cfg(target_os = "macos")]
    if cx.has_global::<macos::Controller>() {
        return Some(MenuItem::action("Check for Updates…", CheckForUpdates));
    }
    let _ = cx;
    None
}

#[cfg(target_os = "macos")]
mod macos {
    use gpui::Global;
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{MainThreadMarker, msg_send};
    use objc2_foundation::{NSBundle, NSString};

    pub(super) struct Controller {
        updater: Retained<AnyObject>,
        _framework: Retained<NSBundle>,
    }

    impl Global for Controller {}

    impl Controller {
        #[allow(
            unsafe_code,
            reason = "Sparkle 2's main-thread Objective-C controller is loaded from the signed application bundle"
        )]
        pub(super) fn start() -> Result<Option<Self>, String> {
            MainThreadMarker::new().ok_or("Sparkle requires the main thread")?;
            let app = NSBundle::mainBundle();
            if app
                .objectForInfoDictionaryKey(&NSString::from_str("SUFeedURL"))
                .is_none()
            {
                return Ok(None);
            }
            let frameworks = app
                .privateFrameworksPath()
                .ok_or("Missing Frameworks folder")?;
            let path = NSString::from_str(&format!("{frameworks}/Sparkle.framework"));
            let sparkle =
                NSBundle::bundleWithPath(&path).ok_or("Missing bundled Sparkle.framework")?;
            unsafe { sparkle.loadAndReturnError() }.map_err(|error| error.to_string())?;
            let class = AnyClass::get(c"SPUStandardUpdaterController")
                .ok_or("Sparkle's updater controller class is missing")?;
            let controller: Option<Retained<AnyObject>> = unsafe {
                let allocated: Allocated<AnyObject> = msg_send![class, alloc];
                msg_send![
                    allocated,
                    initWithStartingUpdater: Bool::YES,
                    updaterDelegate: std::ptr::null::<AnyObject>(),
                    userDriverDelegate: std::ptr::null::<AnyObject>()
                ]
            };
            controller
                .map(|updater| Self {
                    updater,
                    _framework: sparkle,
                })
                .map(Some)
                .ok_or_else(|| "Sparkle updater initialization failed".into())
        }

        #[allow(
            unsafe_code,
            reason = "These selectors are the Sparkle 2 standard controller API and run on the main thread"
        )]
        pub(super) fn check(&self) {
            if MainThreadMarker::new().is_none() {
                return;
            }
            let updater: Retained<AnyObject> = unsafe { msg_send![&*self.updater, updater] };
            let can_check: Bool = unsafe { msg_send![&*updater, canCheckForUpdates] };
            if can_check.as_bool() {
                let _: () = unsafe {
                    msg_send![&*self.updater, checkForUpdates: std::ptr::null::<AnyObject>()]
                };
            }
        }
    }
}
