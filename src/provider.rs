//! Adding the chat to an application.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::application::Application;
use crate::transcription::Transcription;
use crate::{ChatContext, ChatDirectory, ChatEvents, Retention, Transcriber, Uploads};

laravel::db::migrations!(fn migrations = "database/migrations");

/// Adds the chat to an application: its tables, its job that writes down voice messages, and what the application
/// chose.
///
/// ```no_run
/// use laravel::Application;
/// use laravel_rust_chat::{ChatServiceProvider, Uploads};
///
/// let app = Application::configure().with_providers(|providers| {
///     providers.add(ChatServiceProvider::new().uploads(Uploads { max_files: 5, ..Uploads::default() }));
/// });
/// ```
#[derive(Debug, Default)]
#[must_use]
pub struct ChatServiceProvider {
    application: Application,
    transcription: Transcription,
    uploads: Uploads,
    retention: Retention,
}

impl ChatServiceProvider {
    /// The chat with the defaults of [`Uploads`] and [`Retention`], and voice messages without transcripts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes down what each voice message says with `transcriber`, in a queued job once the message is sent.
    pub fn transcribe_with(mut self, transcriber: impl Transcriber) -> Self {
        self.transcription = Transcription::by(transcriber);
        self
    }

    /// Shows and finds the members with `directory`.
    pub fn directory(mut self, directory: impl ChatDirectory) -> Self {
        self.application.with_directory(directory);
        self
    }

    /// Lets the channels of contexts be opened and joined as `contexts` says, and shows them as it describes them.
    pub fn contexts(mut self, contexts: impl ChatContext) -> Self {
        self.application.with_contexts(contexts);
        self
    }

    /// Announces each new message with `events` too, such as a push to a phone, in a queued job.
    pub fn events(mut self, events: impl ChatEvents) -> Self {
        self.application.with_events(events);
        self
    }

    /// Sends the chat's events as signed webhooks too, such as to the service of an AI agent, each in a queued job.
    #[cfg(feature = "webhooks")]
    pub fn webhooks(mut self, webhooks: crate::SignedWebhooks) -> Self {
        self.application.with_webhooks(webhooks);
        self
    }

    /// How large and how many the files of one message may be.
    pub const fn uploads(mut self, uploads: Uploads) -> Self {
        self.uploads = uploads;
        self
    }

    /// How long conversations are kept: [`prune`](crate::prune) deletes what is older, every day at 03:00 UTC.
    pub const fn retention(mut self, retention: Retention) -> Self {
        self.retention = retention;
        self
    }
}

impl ServiceProvider for ChatServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.instance(self.application.clone());
        app.instance(self.transcription.clone());
        app.instance(self.uploads);
        app.instance(self.retention);
        app.migrations().add(migrations());
        app.translations(laravel::embed!("lang"));
        app.discover(env!("CARGO_CRATE_NAME"));
        app.schedule().command("chat:prune").daily_at("03:00");
    }
}
