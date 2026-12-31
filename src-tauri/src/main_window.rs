use tauri::{App, WebviewWindowBuilder};

const MAIN_WINDOW_LABEL: &str = "main";

pub fn create_main_window(app: &App) -> tauri::Result<()> {
    let window_config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW_LABEL)
        .ok_or(tauri::Error::WindowNotFound)?;

    let window_builder = WebviewWindowBuilder::from_config(app, window_config)?;

    #[cfg(target_os = "macos")]
    let window_builder = match full_refresh_rate::webview_configuration() {
        Some(configuration) => window_builder.with_webview_configuration(configuration),
        None => window_builder,
    };

    window_builder.build()?;
    Ok(())
}

#[cfg(target_os = "macos")]
mod full_refresh_rate {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObjectProtocol};
    use objc2::{msg_send, sel, ClassType, MainThreadMarker};
    use objc2_foundation::{NSArray, NSObject, NSString};
    use objc2_web_kit::{WKPreferences, WKWebViewConfiguration};

    const FRAME_CAP_FEATURE_KEY: &str = "PreferPageRenderingUpdatesNear60FPSEnabled";

    /// WebKit draws pages near 60 fps on faster displays unless this is off before the page exists.
    pub fn webview_configuration() -> Option<Retained<WKWebViewConfiguration>> {
        let main_thread = MainThreadMarker::new()?;
        // SAFETY: Both calls run on the main thread, as WebKit requires.
        let (configuration, preferences) = unsafe {
            let configuration = WKWebViewConfiguration::new(main_thread);
            let preferences = configuration.preferences();
            (configuration, preferences)
        };

        if !disable_frame_cap(&preferences) {
            tracing::warn!("WebKit no longer exposes its frame cap");
        }
        Some(configuration)
    }

    fn disable_frame_cap(preferences: &WKPreferences) -> bool {
        let Some(frame_cap_feature) = find_frame_cap_feature() else {
            return false;
        };
        if !preferences.respondsToSelector(sel!(_setEnabled:forFeature:)) {
            return false;
        }

        // SAFETY: The selector exists and takes a BOOL and a feature from `+[WKPreferences _features]`.
        let () =
            unsafe { msg_send![preferences, _setEnabled: false, forFeature: &*frame_cap_feature] };
        true
    }

    fn find_frame_cap_feature() -> Option<Retained<NSObject>> {
        let preferences_class: &AnyObject = WKPreferences::class().as_ref();
        // SAFETY: Every class object answers `respondsToSelector:`.
        let lists_features: bool =
            unsafe { msg_send![preferences_class, respondsToSelector: sel!(_features)] };
        if !lists_features {
            return None;
        }

        // SAFETY: The selector exists and returns an array of WebKit feature objects.
        let features: Retained<NSArray<NSObject>> =
            unsafe { msg_send![WKPreferences::class(), _features] };
        features.iter().find(|feature| {
            if !feature.respondsToSelector(sel!(key)) {
                return false;
            }
            // SAFETY: The selector exists and returns the feature's name.
            let key: Retained<NSString> = unsafe { msg_send![&**feature, key] };
            key.to_string() == FRAME_CAP_FEATURE_KEY
        })
    }
}
