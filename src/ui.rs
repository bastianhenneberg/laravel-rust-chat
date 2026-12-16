//! The package's pages and components for the application's frontend. They come with the crate, so `cargo update`
//! brings the pages that belong to the handlers; `laravel chat:ui` writes them into the application, where
//! Vite builds them with its own pages.
//!
//! The pages are built from the application's shadcn/ui components, which shadcn puts at `@/components/ui/<name>` in
//! every application, so they look like the rest of it. The command checks they are there before it writes anything.

use std::path::Path;

use laravel::config::Section;
use laravel::config::app::App;
use laravel::console::{Console, command};
use laravel_rust_support::Pages;

/// Every file the package writes, by its path under `resources/js`, the same in this repository and in the
/// application. A test checks the list against the folders.
const PAGES: Pages = laravel_rust_support::pages![
    "pages/vendor/chat/Index.tsx",
    "vendor/chat/answers.ts",
    "vendor/chat/api.ts",
    "vendor/chat/composer.tsx",
    "vendor/chat/connection.ts",
    "vendor/chat/document.tsx",
    "vendor/chat/embedded.tsx",
    "vendor/chat/frame.tsx",
    "vendor/chat/history.tsx",
    "vendor/chat/i18n.ts",
    "vendor/chat/icons.tsx",
    "vendor/chat/keeping.ts",
    "vendor/chat/list.tsx",
    "vendor/chat/manage.tsx",
    "vendor/chat/message.tsx",
    "vendor/chat/offline.ts",
    "vendor/chat/panels.tsx",
    "vendor/chat/people.tsx",
    "vendor/chat/player.tsx",
    "vendor/chat/queued.tsx",
    "vendor/chat/realtime.ts",
    "vendor/chat/slots.tsx",
    "vendor/chat/start.tsx",
    "vendor/chat/state.ts",
    "vendor/chat/status.tsx",
    "vendor/chat/toasts.ts",
    "vendor/chat/voice.tsx",
];

/// Write the package's pages into `resources/js`, replacing what an earlier version wrote there.
///
/// Writes nothing while a shadcn/ui component the pages use is missing, or while a file of the application's own or
/// a symbolic link is where a page goes, and says what to do.
#[command("chat:ui")]
pub async fn write(app: Section<App>, console: &mut Console) -> laravel::Result<u8> {
    match PAGES.write(&app.resource_path("js")) {
        Ok(written) => {
            console.success(written.to_string());
            Ok(0)
        }
        Err(refusal) => {
            console.error(refusal.to_string());
            Ok(1)
        }
    }
}

/// Fails the test when the application's copy of the pages, in `resources_js`, isn't the one of this version.
///
/// Call it in a test of the application, so `cargo update` turns the suite red until `laravel chat:ui` ran.
///
/// ```no_run
/// #[test]
/// fn the_pages_of_the_packages_are_current() {
///     laravel_rust_chat::assert_ui_current("resources/js");
/// }
/// ```
///
/// # Panics
///
/// When a file is missing, differs, or doesn't belong to the package.
pub fn assert_ui_current(resources_js: impl AsRef<Path>) {
    PAGES.assert_current(resources_js.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_every_file_of_the_package_folders() -> std::io::Result<()> {
        let unlisted = PAGES.unlisted(&Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/js"))?;

        assert!(unlisted.is_empty(), "not in PAGES: {unlisted:?}");
        Ok(())
    }

    #[test]
    fn the_pages_need_the_shadcn_components_they_import() {
        assert_eq!(
            PAGES.shadcn_components().into_iter().collect::<Vec<_>>(),
            [
                "avatar",
                "badge",
                "button",
                "checkbox",
                "dialog",
                "dropdown-menu",
                "empty",
                "field",
                "input",
                "select",
                "sheet",
                "textarea"
            ]
        );
    }
}
