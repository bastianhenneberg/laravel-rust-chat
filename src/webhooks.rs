//! The chat's events as webhooks for the endpoints the application names, signed as
//! [Standard Webhooks](https://www.standardwebhooks.com) asks: an AI agent's service hears of a message for it, or of
//! being added to a conversation, and answers through the chat's MCP tools.
//!
//! Each event goes to each endpoint of the member it is for, in a queued job of its own (`chat.webhook`), as
//! `{"type", "timestamp", "data"}` with the headers `webhook-id`, `webhook-timestamp` and `webhook-signature`. The job
//! reads what it sends when it sends it: a message deleted since, or a member who left since, is not told. An endpoint
//! that answers `2xx` has it; `410` is gone, which the application hears; `429`, `5xx`, a timeout or no answer is tried
//! again later, after the time a `Retry-After` names when it names one; any other answer is given up on.
//!
//! The URL of an endpoint is the application's to check when someone gives it; the chat still refuses one that would
//! reach the server's own network: it sends only over HTTPS to a host name or address on the public internet,
//! connects to the addresses it checked, follows no redirect and asks no proxy. A test or a development machine may
//! [allow private networks](SignedWebhooks::allow_private_networks).

use std::error::Error as StdError;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::db::{self, col};
use laravel::http::client::{self, reqwest};
use laravel::prelude::*;
use laravel::queue::{Attempt, Queueable, job};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;

use crate::application::Application;
use crate::locking::{membership, now};
use crate::rows::{MessageRow, loaded};
use crate::{ConversationId, Member, MessageId};

/// How long an endpoint has to answer.
const TIMEOUT_SECONDS: u64 = 15;

/// How often an event is tried, the first time included.
const TRIES: u32 = 8;

/// How long the next try waits after each try that wasn't answered.
const WAITS: [i64; 7] = [10, 60, 5 * 60, 30 * 60, 2 * 60 * 60, 6 * 60 * 60, 6 * 60 * 60];

/// The longest wait a `Retry-After` is followed for.
const LONGEST_WAIT: i64 = 6 * 60 * 60;

/// The secret of an endpoint, as Standard Webhooks gives it: `whsec_` and 24 to 64 bytes in Base64.
///
/// It shows nowhere: neither in a log nor in a job, which names the endpoint alone and asks the application for its
/// secret when it sends.
#[derive(Clone)]
pub struct WebhookSecret(Vec<u8>);

impl WebhookSecret {
    /// The secret `text`, with or without `whsec_` in front.
    ///
    /// # Errors
    ///
    /// When it isn't Base64, or not 24 to 64 bytes long.
    pub fn parse(text: &str) -> Result<Self, InvalidSecret> {
        let encoded = text.strip_prefix("whsec_").unwrap_or(text);
        let key = STANDARD.decode(encoded).map_err(|_not_base64| InvalidSecret)?;
        if (24..=64).contains(&key.len()) {
            Ok(Self(key))
        } else {
            Err(InvalidSecret)
        }
    }

    /// The `webhook-signature` of `body` sent as `id` at `timestamp`, in seconds since 1970: `v1,` and the
    /// HMAC-SHA256 of `id.timestamp.body` in Base64.
    #[must_use]
    pub fn sign(&self, id: &str, timestamp: i64, body: &[u8]) -> String {
        // A key of any length is fit for HMAC, so this can't fail.
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.0).unwrap_or_else(|_| unreachable!());
        mac.update(format!("{id}.{timestamp}.").as_bytes());
        mac.update(body);
        format!("v1,{}", STANDARD.encode(mac.finalize().into_bytes()))
    }
}

impl fmt::Debug for WebhookSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebhookSecret(..)")
    }
}

/// A secret that isn't one Standard Webhooks gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidSecret;

impl fmt::Display for InvalidSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("A webhook secret is whsec_ and 24 to 64 bytes in Base64.")
    }
}

impl StdError for InvalidSecret {}

/// The application's key of an endpoint, which a queued job keeps in place of its URL and secret.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EndpointId(String);

impl EndpointId {
    /// The endpoint the application keeps as `key`.
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    /// The application's key.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where an endpoint is, and the secret its events are signed with.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Endpoint {
    /// Its URL.
    pub url: String,
    /// Its secret.
    pub secret: WebhookSecret,
}

impl Endpoint {
    /// The endpoint at `url` with `secret`.
    pub fn new(url: impl Into<String>, secret: WebhookSecret) -> Self {
        Self {
            url: url.into(),
            secret,
        }
    }
}

/// Which endpoints hear of the chat's events for which members, as the application keeps them: such as the service
/// of an AI agent, for the agent.
pub trait WebhookSubscribers: Send + Sync + 'static {
    /// The endpoints of `members`, all in one go: each member with each of their endpoints.
    fn subscriptions(
        &self,
        members: &[Member],
    ) -> impl Future<Output = laravel::Result<Vec<(Member, EndpointId)>>> + Send;

    /// The endpoint `id` as it is now, when it is there: asked each time an event is sent, so that a changed secret
    /// counts at once.
    fn endpoint(&self, id: &EndpointId) -> impl Future<Output = laravel::Result<Option<Endpoint>>> + Send;

    /// The endpoint `id` answered `410 Gone`: it wants no more events. Nothing happens unless the application does
    /// something, such as switching it off.
    fn gone(&self, id: &EndpointId) -> impl Future<Output = laravel::Result<()>> + Send {
        let _ = id;
        std::future::ready(Ok(()))
    }
}

/// The chat's events as signed webhooks for the endpoints `subscribers` names.
///
/// ```ignore
/// ChatServiceProvider::new().webhooks(SignedWebhooks::new(AgentEndpoints))
/// ```
#[derive(Clone)]
pub struct SignedWebhooks {
    subscribers: Arc<dyn AnySubscribers>,
    private_networks: bool,
    timeout: Duration,
}

impl SignedWebhooks {
    /// Webhooks for the endpoints `subscribers` names, on the public internet alone.
    pub fn new(subscribers: impl WebhookSubscribers) -> Self {
        Self {
            subscribers: Arc::new(subscribers),
            private_networks: false,
            timeout: Duration::from_secs(TIMEOUT_SECONDS),
        }
    }

    /// Sends to endpoints in private networks and on this machine too, also over plain HTTP: for a test or a
    /// development machine, never where someone else names an endpoint.
    #[must_use]
    pub const fn allow_private_networks(mut self) -> Self {
        self.private_networks = true;
        self
    }

    /// How long an endpoint has to answer: 15 seconds unless this says otherwise.
    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

impl fmt::Debug for SignedWebhooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedWebhooks")
            .field("private_networks", &self.private_networks)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// A future of one of the application's answers, boxed so that the container can hold any implementation.
type Answer<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;

trait AnySubscribers: Send + Sync {
    fn subscriptions<'a>(&'a self, members: &'a [Member]) -> Answer<'a, Vec<(Member, EndpointId)>>;
    fn endpoint<'a>(&'a self, id: &'a EndpointId) -> Answer<'a, Option<Endpoint>>;
    fn gone<'a>(&'a self, id: &'a EndpointId) -> Answer<'a, ()>;
}

impl<T: WebhookSubscribers> AnySubscribers for T {
    fn subscriptions<'a>(&'a self, members: &'a [Member]) -> Answer<'a, Vec<(Member, EndpointId)>> {
        Box::pin(WebhookSubscribers::subscriptions(self, members))
    }

    fn endpoint<'a>(&'a self, id: &'a EndpointId) -> Answer<'a, Option<Endpoint>> {
        Box::pin(WebhookSubscribers::endpoint(self, id))
    }

    fn gone<'a>(&'a self, id: &'a EndpointId) -> Answer<'a, ()> {
        Box::pin(WebhookSubscribers::gone(self, id))
    }
}

/// What a member hears of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Happened {
    /// A new message in a conversation of theirs, which mentions them or not.
    Message {
        conversation_id: ConversationId,
        message_id: MessageId,
        mentioned: bool,
    },
    /// They were added to a conversation.
    Added { conversation_id: ConversationId },
    /// They left a conversation, or were taken out of it.
    Removed { conversation_id: ConversationId },
}

impl Happened {
    /// The type Standard Webhooks names it with.
    const fn kind(&self) -> &'static str {
        match self {
            Self::Message { mentioned: true, .. } => "chat.mention",
            Self::Message { .. } => "chat.message.created",
            Self::Added { .. } => "chat.member.added",
            Self::Removed { .. } => "chat.member.removed",
        }
    }

    /// The `webhook-id` of what `member` hears, the same on every try so that an endpoint can tell a repeat. A
    /// member can be added again after leaving: then the moment tells one from the other.
    fn id(&self, member: Member, at: Timestamp) -> String {
        let member = member.to_string().replace(':', "");
        match self {
            Self::Message { message_id, .. } => format!("msg_chat_{message_id}_{member}"),
            Self::Added { conversation_id } => {
                format!("msg_chat_added_{conversation_id}_{member}_{}", at.as_millisecond())
            }
            Self::Removed { conversation_id } => {
                format!("msg_chat_removed_{conversation_id}_{member}_{}", at.as_millisecond())
            }
        }
    }

    /// What `member` may read of it now, as the `data` of the webhook; none when they may read nothing of it any more:
    /// the message was deleted, or they left the conversation.
    async fn data(&self, member: Member) -> laravel::Result<Option<serde_json::Value>> {
        match self {
            Self::Message {
                conversation_id,
                message_id,
                mentioned,
            } => {
                if is_gone(membership(*conversation_id, member).await)? {
                    return Ok(None);
                }
                let row: Option<MessageRow> = db::table("chat_messages")
                    .filter(col("id").eq(*message_id))
                    .filter(col("conversation_id").eq(*conversation_id))
                    .filter(col("deleted_at").is_null())
                    .first()
                    .await?;
                let Some(row) = row else {
                    return Ok(None);
                };
                let message = loaded(vec![row], member).await?.pop();
                Ok(message.map(|message| {
                    json!({
                        "conversation_id": conversation_id,
                        "member": member,
                        "mentioned": mentioned,
                        "message": message,
                    })
                }))
            }
            Self::Added { conversation_id } => {
                if is_gone(membership(*conversation_id, member).await)? {
                    return Ok(None);
                }
                Ok(Some(json!({ "conversation_id": conversation_id, "member": member })))
            }
            Self::Removed { conversation_id } => {
                Ok(Some(json!({ "conversation_id": conversation_id, "member": member })))
            }
        }
    }
}

/// Whether a membership is gone, as `404` says; any other error stays one.
fn is_gone<T>(found: laravel::Result<T>) -> laravel::Result<bool> {
    match found {
        Ok(_) => Ok(false),
        Err(error) if error.status() == StatusCode::NOT_FOUND => Ok(true),
        Err(error) => Err(error),
    }
}

/// Queues the webhooks of a new message for its `recipients`, each with whether it mentions them.
pub(crate) async fn message_sent(
    conversation_id: ConversationId,
    message_id: MessageId,
    recipients: Vec<(Member, bool)>,
) -> laravel::Result<()> {
    let events = recipients
        .into_iter()
        .map(|(member, mentioned)| {
            let happened = Happened::Message {
                conversation_id,
                message_id,
                mentioned,
            };
            (member, happened)
        })
        .collect();
    fan_out(events).await
}

/// Queues the webhooks of members `added` to the conversation and `removed` from it, each for themselves.
pub(crate) async fn members_changed(
    conversation_id: ConversationId,
    added: &[Member],
    removed: &[Member],
) -> laravel::Result<()> {
    let events = added
        .iter()
        .map(|member| (*member, Happened::Added { conversation_id }))
        .chain(
            removed
                .iter()
                .map(|member| (*member, Happened::Removed { conversation_id })),
        )
        .collect();
    fan_out(events).await
}

/// Queues `events`, when the application sends webhooks: the job that finds their endpoints runs once they are
/// committed.
async fn fan_out(events: Vec<(Member, Happened)>) -> laravel::Result<()> {
    if events.is_empty() || !laravel::resolve::<Application>().await?.sends_webhooks() {
        return Ok(());
    }
    FanOut { at: now()?, events }.dispatch().await?;
    Ok(())
}

/// Finds the endpoints of the members who hear of `events`, and queues one delivery for each.
#[derive(Debug, Serialize, Deserialize, Queueable)]
struct FanOut {
    at: Timestamp,
    events: Vec<(Member, Happened)>,
}

#[job(name = "chat.webhooks", tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl FanOut {
    async fn handle(self, application: Inject<Application>) -> laravel::Result<()> {
        let Some(webhooks) = application.webhooks() else {
            return Ok(());
        };
        let mut members: Vec<Member> = self.events.iter().map(|(member, _)| *member).collect();
        members.sort_unstable();
        members.dedup();
        let subscriptions = webhooks.subscribers.subscriptions(&members).await?;
        for (member, happened) in self.events {
            for (_, endpoint) in subscriptions.iter().filter(|(subscriber, _)| *subscriber == member) {
                WebhookDelivery {
                    endpoint: endpoint.clone(),
                    member,
                    id: happened.id(member, self.at),
                    at: self.at,
                    happened: happened.clone(),
                }
                .dispatch()
                .await?;
            }
        }
        Ok(())
    }
}

/// One of the chat's events on its way to one endpoint, as a queued job (`chat.webhook`), tried up to eight times
/// over about fifteen hours.
#[derive(Clone, Debug, Serialize, Deserialize, Queueable)]
pub struct WebhookDelivery {
    endpoint: EndpointId,
    member: Member,
    id: String,
    at: Timestamp,
    happened: Happened,
}

impl WebhookDelivery {
    /// The endpoint it goes to.
    #[must_use]
    pub const fn endpoint(&self) -> &EndpointId {
        &self.endpoint
    }

    /// The member it is for.
    #[must_use]
    pub const fn member(&self) -> Member {
        self.member
    }

    /// Its `webhook-id`.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

#[job(name = "chat.webhook", tries = 8)]
impl WebhookDelivery {
    async fn handle(self, application: Inject<Application>, attempt: &Attempt) -> laravel::Result<()> {
        let Some(webhooks) = application.webhooks() else {
            return Ok(());
        };
        let Some(endpoint) = webhooks.subscribers.endpoint(&self.endpoint).await? else {
            return Ok(());
        };
        let Some(data) = self.happened.data(self.member).await? else {
            return Ok(());
        };
        if let Err(reason) = webhooks.check(&endpoint.url) {
            attempt.fail(laravel::Error::msg(format!(
                "The webhook endpoint is refused: {reason}."
            )));
            return Ok(());
        }
        let body = serde_json::to_vec(&json!({
            "type": self.happened.kind(),
            "timestamp": self.at,
            "data": data,
        }))?;
        let timestamp = now()?.as_second();
        let private_networks = webhooks.private_networks;
        let sent = client::post(&endpoint.url)
            .header("webhook-id", &self.id)
            .header("webhook-timestamp", timestamp.to_string())
            .header("webhook-signature", endpoint.secret.sign(&self.id, timestamp, &body))
            .body(body, "application/json")
            .timeout(webhooks.timeout)
            .configure_transport(move |transport| guarded(transport, private_networks))
            .send()
            .await;
        let wait = match sent {
            Ok(response) if response.status().is_success() => return Ok(()),
            Ok(response) if response.status() == StatusCode::GONE => {
                return webhooks.subscribers.gone(&self.endpoint).await;
            }
            Ok(response)
                if response.status() == StatusCode::TOO_MANY_REQUESTS || response.status().is_server_error() =>
            {
                retry_after(response.header("retry-after"))
            }
            Ok(response) => {
                let status = response.status();
                attempt.fail(laravel::Error::msg(format!("The webhook endpoint answered {status}.")));
                return Ok(());
            }
            // No answer, a timeout included: the endpoint may be back in a moment.
            Err(_) => None,
        };
        let tried = attempt.number();
        if tried >= TRIES {
            return Err(laravel::Error::msg(
                "The webhook endpoint didn't take it in eight tries.",
            ));
        }
        let index = usize::try_from(tried).unwrap_or(usize::MAX).saturating_sub(1);
        let wait = wait.unwrap_or_else(|| WAITS[index.min(WAITS.len() - 1)]);
        attempt.release(wait.seconds());
        Ok(())
    }
}

/// The seconds a `Retry-After` of seconds asks to wait, up to six hours.
fn retry_after(header: Option<&str>) -> Option<i64> {
    header
        .and_then(|seconds| seconds.trim().parse::<i64>().ok())
        .filter(|seconds| *seconds >= 0)
        .map(|seconds| seconds.min(LONGEST_WAIT))
}

impl SignedWebhooks {
    /// Why the chat doesn't send to `url`, if it doesn't: it isn't HTTPS, has user information, or names an address
    /// that isn't public. A host name is checked when it is resolved.
    fn check(&self, url: &str) -> Result<(), &'static str> {
        let url = reqwest::Url::parse(url).map_err(|_unreadable| "it isn't a URL")?;
        if !(url.scheme() == "https" || (self.private_networks && url.scheme() == "http")) {
            return Err("it isn't HTTPS");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("it has user information");
        }
        let host = url.host_str().ok_or("it has no host")?;
        // The URL is parsed as a browser would: an address in another spelling, such as 2130706433, is written out.
        let address = host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>();
        match address {
            Ok(address) if !self.private_networks && !is_public(address) => {
                Err("it names an address that isn't public")
            }
            _ => Ok(()),
        }
    }
}

/// The transport a webhook is sent with: no redirect, no proxy, and unless private networks are allowed, only to
/// public addresses, also when a name resolves to another one than it did a moment ago.
fn guarded(transport: reqwest::ClientBuilder, private_networks: bool) -> reqwest::ClientBuilder {
    let transport = transport.redirect(reqwest::redirect::Policy::none()).no_proxy();
    if private_networks {
        transport
    } else {
        transport.dns_resolver(Arc::new(PublicOnly))
    }
}

/// Resolves a host to its public addresses alone, so that a webhook can't reach the server's own network.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if !are_all_public(&addresses) {
                let refused: Box<dyn StdError + Send + Sync> =
                    format!("{host} resolves to an address that isn't public").into();
                return Err(refused);
            }
            let addresses: reqwest::dns::Addrs = Box::new(addresses.into_iter());
            Ok(addresses)
        })
    }
}

/// Whether a name resolved to `addresses` may be connected to: there is one, and every one is public, so that a name
/// with one public and one inner address can't lead into the server's own network.
fn are_all_public(addresses: &[SocketAddr]) -> bool {
    !addresses.is_empty() && addresses.iter().all(|address| is_public(address.ip()))
}

/// Whether `address` is reachable on the public internet: none of the loopback, private, link-local, shared,
/// documentation, benchmarking, multicast or reserved ranges, also not as an IPv6 form of one.
fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !(address.is_unspecified()
        || address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_broadcast()
        || address.is_documentation()
        || address.is_multicast()
        || a == 0
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..20).contains(&b))
        || a >= 240)
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_v4(mapped);
    }
    let segments = address.segments();
    // NAT64 (64:ff9b::/96) and 6to4 (2002::/16) carry an IPv4 address that decides. The local-use NAT64 prefix
    // (64:ff9b:1::/48) and Teredo (2001::/32) may carry any of the network's own, so they are never public.
    if segments[..3] == [0x64, 0xff9b, 1] || segments[..2] == [0x2001, 0] {
        return false;
    }
    if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        let [_, _, _, _, _, _, high, low] = segments;
        return is_public_v4(Ipv4Addr::from((u32::from(high) << 16) | u32::from(low)));
    }
    if segments[0] == 0x2002 {
        return is_public_v4(Ipv4Addr::from((u32::from(segments[1]) << 16) | u32::from(segments[2])));
    }
    !(address.is_unspecified()
        || address.is_loopback()
        || address.is_multicast()
        || segments[..4] == [0, 0, 0, 0]
        || (segments[0] & 0xfe00) == 0xfc00
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xffc0) == 0xfec0
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || (segments[0] == 0x0100 && segments[1..4] == [0, 0, 0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_the_servers_own_networks_are_not_public() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "::",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::a00:1",
            "2002:a00:1::",
            "2001:db8::1",
            "64:ff9b:1::a9fe:a9fe",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
        ] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
        for address in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn a_name_is_connected_to_only_when_every_address_it_resolves_to_is_public() {
        let public: SocketAddr = "1.1.1.1:443".parse().unwrap();
        let inner: SocketAddr = "127.0.0.1:443".parse().unwrap();

        assert!(are_all_public(&[public]));
        assert!(!are_all_public(&[public, inner]));
        assert!(!are_all_public(&[inner, public]));
        assert!(!are_all_public(&[]));
    }

    #[test]
    fn a_retry_after_in_seconds_is_followed_up_to_six_hours() {
        assert_eq!(retry_after(Some("30")), Some(30));
        assert_eq!(retry_after(Some("86400")), Some(LONGEST_WAIT));
        assert_eq!(retry_after(Some("Wed, 21 Oct 2015 07:28:00 GMT")), None);
        assert_eq!(retry_after(Some("-1")), None);
        assert_eq!(retry_after(None), None);
    }
}
