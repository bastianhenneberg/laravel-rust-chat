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
    ChatAbility, ChatAccount, ChatContext, ChatDirectory, ChatEvents, ChatServiceProvider, ChatUser, Context,
    ContextLink, Delivery, Member, MessageId, Profile, Recording, Transcriber,
};
use serde_json::Value;

laravel::db::migrations!(pub fn migrations = "tests/migrations");

pub fn configure() -> ApplicationBuilder {
    configure_chat(chat()).refresh_database()
}

/// The chat as this application gives it: its directory, its projects, its announcer and its speech-to-text fake.
pub fn chat() -> ChatServiceProvider {
    ChatServiceProvider::new()
        .directory(Directory)
        .contexts(Projects)
        .events(Announcer)
        .transcribe_with(Whisper)
}

/// The application with `chat`, on the database as it is.
pub fn configure_chat(chat: ChatServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>().discover(env!("CARGO_CRATE_NAME"));
        })
        .with_providers(move |providers| {
            providers.add(chat);
            // Only the page types, as an application generates them: the routes' functions are the application's to
            // write, under the prefix it mounts the routes at.
            #[cfg(feature = "ui")]
            providers.add(
                laravel_rust_wayfinder::WayfinderServiceProvider::new()
                    .except([env!("CARGO_CRATE_NAME"), "laravel_rust_chat"]),
            );
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/login", login);
                route.prefix("/chat").group(laravel_rust_chat::routes::<User>);
            });
            routing.channels(laravel_rust_chat::channels::<User>);
        })
        .with_middleware(|middleware, _| {
            #[cfg(feature = "ui")]
            middleware.web(|web| {
                web.append(laravel::inertia::middleware(Pages));
            });
            #[cfg(not(feature = "ui"))]
            let _ = middleware;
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
}

/// The page around the chat's page, as small as Inertia lets it be.
#[cfg(feature = "ui")]
pub struct Pages;

#[cfg(feature = "ui")]
impl laravel::inertia::Middleware for Pages {
    fn root_view(&self, page: &laravel::inertia::RootPage<'_>) -> laravel::Result<laravel::view::Html> {
        Ok(laravel::view::Html::raw(format!(
            "<html><head>{}</head><body>{}</body></html>",
            page.head(),
            page.body()
        )))
    }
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

    /// The account as a signed address names it: its member's key, with the colon percent-encoded.
    pub fn in_address(&self) -> String {
        self.member().to_string().replace(':', "%3A")
    }

    /// An account that may use the chat, and nothing more.
    pub async fn using(name: &str) -> laravel::Result<Self> {
        Self::may_do(name, &[ChatAbility::Use]).await
    }

    /// An account that may do everything.
    pub async fn admin(name: &str) -> laravel::Result<Self> {
        use ChatAbility::{CreateChannels, CreateGroups, Export, MentionEveryone, Moderate, Use, UseVoice};
        Self::may_do(
            name,
            &[
                Use,
                CreateGroups,
                CreateChannels,
                MentionEveryone,
                Moderate,
                UseVoice,
                Export,
            ],
        )
        .await
    }
}

impl ChatAccount for User {
    /// The account called `Assistant` is the [`ASSISTANT`], an AI agent with an account of its own.
    fn member(&self) -> Member {
        if self.name == "Assistant" {
            ASSISTANT
        } else {
            Member::Person(self.id)
        }
    }

    /// Reads the account's rights from the database, as an application's permissions do: a change that reads them
    /// in its transaction before it locks shows up in the tests of changes at the same time.
    async fn may(&self, ability: ChatAbility) -> laravel::Result<bool> {
        let abilities: Option<String> = db::table("users")
            .filter(col("id").eq(self.id))
            .value("abilities")
            .await?;
        Ok(abilities
            .unwrap_or_default()
            .split(',')
            .any(|granted| granted == format!("{ability:?}")))
    }
}

impl ChatUser for User {
    type Account = User;

    async fn account(member: Member) -> laravel::Result<Option<User>> {
        let found = match member {
            Member::Person(id) => User::query().find(id).await?,
            _ => User::query().filter(col("name").eq("Assistant")).first().await?,
        };
        Ok(found.filter(|user| user.member() == member))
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

/// The application with the chat's tools for MCP clients, in an area every token reaches, so that the tools alone keep
/// out whoever may not do what they do.
#[cfg(feature = "mcp")]
pub mod mcp {
    use std::sync::Arc;

    use laravel::event::Event;
    use laravel::testing::TestResponse;
    use laravel::testing::prelude::*;
    use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider, HasApiTokens, USER, text};
    use laravel_rust_chat::mcp::ChatHolder;
    use laravel_rust_chat::{ChatAccount, MessageDeleted};
    use laravel_rust_mcp_access::{
        Access, Agent, Caller, McpAccessServiceProvider, McpArea, McpEntrance, McpHolder, NewToken, Notice, Reach,
        Tool, issue,
    };
    use serde_json::Value;

    use laravel::foundation::ApplicationBuilder;

    use super::{User, configure};

    pub const FORBIDDEN: &str = "[mcp-access.forbidden] You may not do that.";
    pub const NOT_FOUND: &str = "[mcp-access.not_found] Not found.";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Chat;

    impl McpArea for Chat {
        const ALL: &'static [Self] = &[Chat];

        fn ability(self) -> Ability {
            const CHAT: Ability = Ability::new("chat", text!("Chat")).preselected();
            CHAT
        }
    }

    impl HasApiTokens for User {
        type Key = i64;

        async fn find_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
            if kind != USER {
                return Ok(None);
            }
            User::query().find(id).await
        }

        fn token_holder_id(&self) -> i64 {
            self.id
        }

        fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
            std::future::ready(Ok(true))
        }

        fn may_grant(&self, _: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
            std::future::ready(Ok(true))
        }
    }

    impl McpHolder for User {
        type Area = Chat;

        fn holder_name(&self) -> String {
            self.name.clone()
        }

        fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
            std::future::ready(Ok(true))
        }

        fn may_reach(&self, _: Chat, _: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
            std::future::ready(Ok(true))
        }

        fn translate(&self, notice: Notice) -> String {
            format!("[{}] {}", notice.key(), notice.english())
        }
    }

    /// The account called `Robot` stands for a holder the chat doesn't know, though it may do everything.
    impl ChatHolder for User {
        type User = User;

        fn chat_account(&self) -> Option<impl ChatAccount + '_> {
            (self.name != "Robot").then_some(self)
        }
    }

    pub fn create_app() -> Application {
        with_mcp(configure())
    }

    /// The application with its tools, in German. It starts in `tests`, without a `lang` of its own: the German is the
    /// package's.
    pub fn german() -> Application {
        with_mcp(
            configure()
                .for_testing(concat!(env!("CARGO_MANIFEST_DIR"), "/tests"))
                .with_envs([("APP_LOCALE", "de")]),
        )
    }

    /// The application with its tools and a listener in the transaction that refuses every deletion of a message once
    /// the chat told of it.
    pub fn refusing_once_deleted() -> Application {
        with_mcp(configure().with_events(|events, _| {
            events.listen_at_dispatch(async |_: Event<MessageDeleted>| -> laravel::Result<()> {
                Err(laravel::abort_with(409, "The message is kept."))
            });
        }))
    }

    /// The application with its tools on the database as it is, for the tests that change one at the same time.
    pub fn mcp_on_the_database() -> Application {
        with_mcp(super::configure_chat(super::chat()))
    }

    /// Agents of a server the application trusts, at `/agents/mcp`: the `x-agent` header names the id of the account
    /// they act for, `;read` after it a client that only reads.
    struct Agents;

    impl McpEntrance for Agents {
        type Holder = User;

        const NAME: &'static str = "agents";

        fn tools() -> Vec<Arc<dyn Tool<User>>> {
            laravel_rust_chat::mcp::tools::<User>(Chat)
        }

        async fn caller(request: &Request) -> laravel::Result<Option<Caller<User>>> {
            let header = request.header("x-agent").unwrap_or_default();
            let (id, access) = match header.split_once(';') {
                Some((id, "read")) => (id, Access::Read),
                _ => (header, Access::ReadWrite),
            };
            let Ok(id) = id.parse::<i64>() else {
                return Ok(None);
            };
            let user = User::query().find(id).await?;
            Ok(user.map(|user| Caller::new(user, Agent::new("assistant"), access)))
        }
    }

    fn with_mcp(builder: ApplicationBuilder) -> Application {
        builder
            .with_providers(|providers| {
                providers.add(
                    ApiTokensServiceProvider::new::<User>()
                        .prefix("cht")
                        .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Chat>())),
                );
                providers.add(
                    McpAccessServiceProvider::new(laravel_rust_chat::mcp::tools::<User>(Chat)).entrance::<Agents>(),
                );
            })
            .with_routing(|routing, _| {
                routing
                    .api(|route| {
                        laravel_rust_mcp_access::routes::<User>(route);
                        laravel_rust_mcp_access::entrance_routes::<Agents>(route, "/agents/mcp");
                    })
                    .api_prefix("");
            })
            .create()
    }

    /// A token of `user` that reads and writes.
    pub async fn token(user: &User) -> laravel::Result<String> {
        issued(user, Access::ReadWrite).await
    }

    /// A token of `user` that only reads.
    pub async fn reading_token(user: &User) -> laravel::Result<String> {
        issued(user, Access::Read).await
    }

    async fn issued(user: &User, access: Access) -> laravel::Result<String> {
        let new = NewToken {
            name: "Agent".to_owned(),
            access,
            areas: vec![Chat],
            expires_in_days: None,
        };
        Ok(issue(user, new).await?.plain_text_token.expose().to_owned())
    }

    /// A JSON-RPC request as an MCP client sends it.
    pub async fn rpc(app: &Application, token: &str, method: &str, params: Value) -> TestResponse {
        app.post("/mcp")
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2025-11-25")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
            .await
    }

    /// The result of calling `tool` with `arguments`.
    pub async fn call(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
        let response = rpc(
            app,
            token,
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )
        .await;
        response.assert_ok();
        response.json()["result"].take()
    }

    /// The answer to an agent of `agent`, as [`Agents`] reads the header, calling `tool` with `arguments`.
    pub async fn call_as_agent(app: &Application, agent: &str, tool: &str, arguments: Value) -> Value {
        let response = app
            .post("/agents/mcp")
            .header("x-agent", agent)
            .header("mcp-protocol-version", "2025-11-25")
            .json(json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": tool, "arguments": arguments },
            }))
            .await;
        response.assert_ok();
        response.json()
    }

    /// The structured result of a call that did its work.
    pub async fn done(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
        let mut result = call(app, token, tool, arguments).await;
        assert_eq!(result["isError"], json!(false), "{tool}: {result}");
        result["structuredContent"].take()
    }

    /// The text of a call that was refused.
    pub async fn refused(app: &Application, token: &str, tool: &str, arguments: Value) -> String {
        let result = call(app, token, tool, arguments).await;
        assert_eq!(result["isError"], json!(true), "{tool}: {result}");
        result["content"][0]["text"].as_str().unwrap_or_default().to_owned()
    }

    /// The fields a refused call names, with their messages.
    pub async fn invalid(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
        let mut result = call(app, token, tool, arguments).await;
        assert_eq!(result["isError"], json!(true), "{tool}: {result}");
        result["structuredContent"]["errors"].take()
    }
}
