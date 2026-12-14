//! Adding the chat to an application.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

laravel::db::migrations!(fn migrations = "database/migrations");

/// Adds the chat's tables to an application.
///
/// ```no_run
/// use laravel::Application;
/// use laravel_rust_chat::ChatServiceProvider;
///
/// let app = Application::configure().with_providers(|providers| {
///     providers.add(ChatServiceProvider::new());
/// });
/// ```
#[derive(Debug, Default)]
#[must_use]
pub struct ChatServiceProvider;

impl ChatServiceProvider {
    /// The chat.
    pub const fn new() -> Self {
        Self
    }
}

impl ServiceProvider for ChatServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
    }
}
