//! Keeps transcript text on the machine. The settings UI offers only the
//! local post-processing provider, but a store written by Handy, or before
//! the UI was reduced, may still name a cloud one; upstream's
//! `transcribe_with_post_process` shortcut would then send transcripts to it.
//! Settings loads move such a store to the local provider, and that shortcut
//! is registered only while post-processing is local.

use crate::settings::{AppSettings, LOCAL_BUILTIN_PROVIDER_ID};

/// Points post-processing at the local provider if a store names another.
/// Run on every settings load; returns whether it changed anything, so the
/// store is written once.
pub fn keep_post_processing_local(settings: &mut AppSettings) -> bool {
    if settings.post_process_provider_id == LOCAL_BUILTIN_PROVIDER_ID {
        return false;
    }
    log::info!(
        "Moving post-processing from '{}' to the local provider",
        settings.post_process_provider_id
    );
    settings.post_process_provider_id = LOCAL_BUILTIN_PROVIDER_ID.to_string();
    true
}

/// Whether upstream's post-processing shortcut may be registered: the user
/// turned post-processing on and it runs on the local provider.
pub fn post_process_shortcut_allowed(settings: &AppSettings) -> bool {
    settings.post_process_enabled && settings.post_process_provider_id == LOCAL_BUILTIN_PROVIDER_ID
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn a_store_with_a_cloud_provider_is_moved_to_the_local_one() {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "openai".to_string();
        assert!(keep_post_processing_local(&mut settings));
        assert_eq!(settings.post_process_provider_id, LOCAL_BUILTIN_PROVIDER_ID);
        assert!(settings
            .post_process_provider(LOCAL_BUILTIN_PROVIDER_ID)
            .is_some());

        // Already local: nothing to write.
        assert!(!keep_post_processing_local(&mut settings));
    }

    #[test]
    fn a_cloud_store_from_disk_is_moved_too() {
        let mut settings: AppSettings = serde_json::from_value(serde_json::json!({
            "post_process_enabled": true,
            "post_process_provider_id": "custom",
        }))
        .unwrap();
        assert!(keep_post_processing_local(&mut settings));
        assert_eq!(settings.post_process_provider_id, LOCAL_BUILTIN_PROVIDER_ID);
        assert!(post_process_shortcut_allowed(&settings));
    }

    #[test]
    fn the_post_process_shortcut_needs_the_local_provider() {
        let mut settings = get_default_settings();
        settings.post_process_enabled = true;
        assert!(post_process_shortcut_allowed(&settings));

        settings.post_process_provider_id = "anthropic".to_string();
        assert!(!post_process_shortcut_allowed(&settings));

        settings.post_process_enabled = false;
        settings.post_process_provider_id = LOCAL_BUILTIN_PROVIDER_ID.to_string();
        assert!(!post_process_shortcut_allowed(&settings));
    }
}
