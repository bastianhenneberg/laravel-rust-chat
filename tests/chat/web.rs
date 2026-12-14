//! A small application with the chat's routes under `/chat`, its channels, accounts that may do some of it, and what
//! the application answers for the chat: a directory, projects as contexts, an announcer and a speech-to-text fake.

use std::collections::HashMap;

use laravel::auth::{Authenticatable, RememberToken};
use laravel::db::{self, col, values};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::{self, create, model};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_chat::{
    ChatAbility, ChatContext, ChatDirectory, ChatEvents, ChatServiceProvider, ChatUser, Context, ContextLink, Delivery,
    Member, MessageId, Profile, Recording, Transcriber,
};
use serde_json::Value;

laravel::db::migrations!(fn migrations = "tests/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>().discover(env!("CARGO_CRATE_NAME"));
        })
        .with_providers(|providers| {
            providers.add(
                ChatServiceProvider::new()
                    .directory(Directory)
                    .contexts(Projects)
                    .events(Announcer)
                    .transcribe_with(Whisper),
            );
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/login", login);
                route.prefix("/chat").group(laravel_rust_chat::routes::<User>);
            });
            routing.channels(laravel_rust_chat::channels::<User>);
        })
        .with_envs([
            ("SESSION_DRIVER", "memory"),
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "chat"),
            ("REVERB_APP_KEY", "chat-key"),
            ("REVERB_APP_SECRET", "chat-secret"),
            // A test that forgets `broadcast::fake` fails at a port nothing listens on, never at a Reverb that runs.
            ("REVERB_HOST", "127.0.0.1"),
            ("REVERB_PORT", "9"),
        ])
        .refresh_database()
}

pub fn create_app() -> Application {
    configure().create()
}

#[laravel::auth::page(login)]
async fn login() -> &'static str {
    "Log in"
}

/// An account of the application, which may do in the chat what its `abilities` name, such as `Use,CreateGroups`.
#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub abilities: String,
}

impl User {
    /// An account called `name` that may do `abilities`.
    pub async fn may_do(name: &str, abilities: &[ChatAbility]) -> laravel::Result<Self> {
        let abilities: Vec<String> = abilities.iter().map(|ability| format!("{ability:?}")).collect();
        create!(User {
            name: name,
            password: "secret",
            abilities: abilities.join(",")
        })
        .await
    }

    /// An account that may use the chat, and nothing more.
    pub async fn using(name: &str) -> laravel::Result<Self> {
        Self::may_do(name, &[ChatAbility::Use]).await
    }

    /// An account that may do everything.
    pub async fn admin(name: &str) -> laravel::Result<Self> {
        use ChatAbility::{CreateChannels, CreateGroups, MentionEveryone, Moderate, Use, UseVoice};
        Self::may_do(
            name,
            &[Use, CreateGroups, CreateChannels, MentionEveryone, Moderate, UseVoice],
        )
        .await
    }
}

impl ChatUser for User {
    fn may(&self, ability: ChatAbility) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self
            .abilities
            .split(',')
            .any(|granted| granted == format!("{ability:?}"))))
    }
}

/// `Person <id>`, with a picture at `/avatars/<id>.png`.
fn profile_of(member: Member) -> Profile {
    Profile::named(format!("Person {}", member.id())).with_avatar(format!("/avatars/{}.png", member.id()))
}

/// The one agent everyone may bring into a conversation.
pub const ASSISTANT: Member = Member::Agent(1);

/// Everyone is `Person <id>`, and is found by a part of that. People who may use the chat, and the [`ASSISTANT`], may
/// be brought into a conversation; nobody else.
pub struct Directory;

impl ChatDirectory for Directory {
    fn profiles(&self, members: &[Member]) -> impl Future<Output = laravel::Result<HashMap<Member, Profile>>> + Send {
        std::future::ready(Ok(members
            .iter()
            .map(|member| (*member, profile_of(*member)))
            .collect()))
    }

    fn search(
        &self,
        _viewer: Member,
        text: &str,
        limit: usize,
    ) -> impl Future<Output = laravel::Result<Vec<(Member, Profile)>>> + Send {
        std::future::ready(Ok((1..=3)
            .map(Member::Person)
            .map(|member| (member, Profile::named(format!("Person {}", member.id()))))
            .filter(|(_, profile)| profile.name.to_lowercase().contains(&text.to_lowercase()))
            .take(limit)
            .collect()))
    }

    fn reachable(&self, _by: Member, members: &[Member]) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send {
        let people: Vec<i64> = members
            .iter()
            .filter_map(|member| match member {
                Member::Person(id) => Some(*id),
                _ => None,
            })
            .collect();
        let assistant = members.contains(&ASSISTANT);
        async move {
            let users: Vec<User> = User::query().filter(col("id").is_in(&people)).get().await?;
            Ok(users
                .iter()
                .filter(|user| user.abilities.split(',').any(|granted| granted == "Use"))
                .map(|user| Member::Person(user.id))
                .chain(assistant.then_some(ASSISTANT))
                .collect())
        }
    }
}

/// The project that everyone takes part in.
pub const OPEN_PROJECT: i64 = 1;

/// Projects: everyone takes part in [`OPEN_PROJECT`], nobody in any other.
pub struct Projects;

impl ChatContext for Projects {
    fn describe(
        &self,
        contexts: &[Context],
    ) -> impl Future<Output = laravel::Result<HashMap<Context, ContextLink>>> + Send {
        std::future::ready(Ok(contexts
            .iter()
            .map(|context| {
                let link = ContextLink::new(
                    format!("Project {}", context.id()),
                    format!("/projects/{}", context.id()),
                );
                (context.clone(), link)
            })
            .collect()))
    }

    fn members(&self, _context: &Context) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send {
        std::future::ready(Ok(Vec::new()))
    }

    fn may_open(&self, _member: Member, context: &Context) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(context.kind() == "project" && context.id() == OPEN_PROJECT))
    }
}

/// Keeps each announcement in the table `announcements`, one row per member who hears of the message.
pub struct Announcer;

impl ChatEvents for Announcer {
    async fn deliver(&self, delivery: Delivery) -> laravel::Result<()> {
        for recipient in delivery.recipients {
            db::table("announcements")
                .insert(values! {
                    message_id: delivery.message_id,
                    member: recipient.member.to_string(),
                    mentioned: recipient.mentioned,
                })
                .await?;
        }
        Ok(())
    }
}

/// Who heard of the message `id`, and whether it mentioned them, in the order they were told.
pub async fn announced(id: MessageId) -> laravel::Result<Vec<(String, bool)>> {
    db::table("announcements")
        .filter(col("message_id").eq(id))
        .order_by(col("id").asc())
        .select(["member", "mentioned"])
        .get()
        .await
}

/// What the fake speech-to-text service hears in every recording.
pub const HEARD: &str = "Die Rechnungen sind bezahlt";

/// A speech-to-text service that hears [`HEARD`] in every recording.
pub struct Whisper;

impl Transcriber for Whisper {
    fn transcribe(&self, recording: Recording) -> impl Future<Output = laravel::Result<String>> + Send {
        assert!(recording.media_type.starts_with("video/"), "{recording:?}");
        std::future::ready(Ok(HEARD.to_owned()))
    }
}

/// The answer to a JSON request of `user` (a guest without one), with `body` when there is one.
pub async fn send(
    app: &Application,
    method: &str,
    path: &str,
    user: Option<&User>,
    body: Option<Value>,
) -> TestResponse {
    let request = match method {
        "GET" => app.get(path),
        "POST" => app.post(path),
        "PUT" => app.put(path),
        "DELETE" => app.delete(path),
        _ => unreachable!("{method}"),
    };
    let request = request.header("accept", "application/json");
    let request = match user {
        Some(user) => request.acting_as(user),
        None => request,
    };
    match body {
        Some(body) => request.json(body).await,
        None => request.await,
    }
}
