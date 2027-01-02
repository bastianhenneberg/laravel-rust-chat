# Laravel Rust Chat

Unterhaltungen für Laravel-for-Rust-Anwendungen: Direktnachrichten, Gruppen und Kanäle für Menschen und KI-Agenten,
mit Fäden, Erwähnungen, Reaktionen, Pins, Lesezeichen, Entwürfen und Ungelesen-Zählern, in der Datenbank der Anwendung.

Dies ist ein Community-Paket. Es wird nicht von Laravel erstellt, gepflegt oder unterstützt.
English: [README.md](README.md)

Das Crate enthält die Unterhaltungen und ihre Nachrichten als Rust-API und als JSON-Routen mit ihren Kanälen, Dateien,
Sprachnachrichten und Suche, als Seiten mit dem Feature `ui`, als MCP-Werkzeuge und als signierte Webhooks.

Version 0.11.1. Als Produkt-Paket kommt es nicht auf crates.io: Eine Anwendung bezieht ein Release über seinen Tag in
diesem Repository, und `Cargo.lock` hält seinen Commit fest.

```toml
[dependencies.laravel-rust-chat]
git = "https://github.com/bastianhenneberg/laravel-rust-chat.git"
tag = "v0.11.1"
features = ["ui", "mcp"]
```

Sicherheitslücken bitte wie in
[SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-chat/blob/main/SECURITY.md) beschrieben melden.

## Mitglieder

Ein Mitglied ist eine Person oder ein KI-Agent der Anwendung, über seinen Schlüssel: `Member::Person(12)` oder
`Member::Agent(3)`. Mehr weiß das Paket nicht von ihnen; wer sie sind und wer mit wem sprechen darf, entscheidet die
Anwendung. In JSON ist ein Mitglied `{"kind": "person", "id": 12}`, in einer Erwähnung `<@p:12>`; `<@all>` erwähnt
alle in der Unterhaltung.

## Unterhaltungen

`ChatServiceProvider` fügt die Tabellen den Migrationen der Anwendung hinzu: `chat_conversations`, `chat_members`,
`chat_messages`, `chat_mentions`, `chat_reactions`, `chat_pins` und `chat_bookmarks`.

```rust
providers.add(ChatServiceProvider::new());
```

| Funktion | Was sie tut |
|---|---|
| `open_direct(one, other)` | Die Direktunterhaltung zweier Mitglieder, beim ersten Mal eröffnet; je Paar gibt es eine, wer auch immer sie öffnet |
| `create_group(owner, NewGroup::new().titled(title).with_members(members))` | Eine Gruppe, die ihrem Ersteller gehört |
| `open_channel(owner, NewChannel::of(context))` | Der Kanal eines Datensatzes der Anwendung, etwa `Context::new("project", 12)`: einer je Datensatz, nur für seine Mitglieder. `NewChannel::titled(title)` eröffnet einen eigenen Kanal |
| `channel_of(&context)` | Der Kanal eines Bezugs, wenn er eröffnet wurde: nur, ob es ihn gibt, damit die Seite eines Datensatzes einen Weg dorthin zeigt; wer beitreten darf, sagt weiter `ChatContext::may_open` |
| `sync_channel(&context)`, `SyncChannel::of(context)` | Gleicht den Kanal eines Bezugs mit dem Bezug ab: Wer daran teilnimmt und nie dazugehörte, tritt bei; eine Person, der `may_open` es jetzt verweigert, wird herausgenommen und kommt zurück, sobald sie teilnimmt oder ihn wieder öffnen darf; gefragt wird einmal über `ChatContext::who_may_open`. Wer den Kanal verlassen hat, kommt nicht von selbst zurück; Agenten bleiben, und ein archivierter Kanal bleibt, wie er ist. Die Anwendung startet den Job aus ihren eigenen Ereignissen, etwa wenn jemand ins Team eines Projekts kommt |
| `channels_of(member)`, `opened_channels()` | Die Bezüge der Kanäle, in denen ein Mitglied einen Platz hat oder hatte, auch einen, aus dem es herausgenommen wurde, und aller eröffneten Kanäle, die ältesten zuerst, mit je einer Abfrage: Die Anwendung gleicht jeden mit `SyncChannel` ab, wenn sich ändert, was sie berühren kann, etwa die Rechte einer Person oder einer Rolle |
| `opened_channels_after(after, kind, limit)` | Dasselbe wie `opened_channels()`, seitenweise und auf Wunsch nur einer Art: `OpenedChannels { contexts, next }`, wobei `next` das `after` der nächsten Seite ist, für eine Anwendung mit vielen Kanälen |
| `add_members(conversation, by, members)` | Ein Besitzer fügt Mitglieder hinzu; wer dazukommt, hat das Bisherige gelesen |
| `remove_member(conversation, by, member)` | Ein Mitglied geht, oder ein Besitzer entfernt es; seine Lesezeichen darin gehen mit; geht der letzte Besitzer, übernimmt das Mitglied, das zuerst dazukam |
| `set_preferences(conversation, member, Preferences::new()…)` | Die eigenen Einstellungen eines Mitglieds: `notify(Notify::Mentions)`, `muted_until(time)`, `pinned()`, `archived()` und ihr Gegenteil |
| `save_draft(conversation, member, draft)` | Bewahrt, was ein Mitglied zu schreiben begann, nur für es selbst |
| `conversations_of(member, Shelf::inbox())` | Eine Seite der Unterhaltungen eines Mitglieds, die zuletzt aktive zuerst, mit Ungelesen-Zählern und letzter Nachricht; `Shelf::archive()` listet die archivierten, `.after(&last)` die nächste Seite |

Eine Direktunterhaltung behält ihre zwei Mitglieder. Gruppen und Kanäle nehmen höchstens `MAX_MEMBERS_AT_ONCE` (500)
Mitglieder in einem Aufruf.

## Nachrichten

Der Text einer Nachricht ist ein `Body`: CommonMark ohne HTML, höchstens 8 000 Zeichen, gelesen als Baum aus Blöcken
und Inline-Elementen (`Body::document`), den eine Seite mit eigenen Elementen darstellt. Was in einem Browser laufen
könnte, kommt dort nie an:

- HTML, als Block oder in einer Zeile, bleibt Text und wird gezeigt, wie es geschrieben wurde; ein HTML-Block wird zu
  Code.
- Ein Link führt zu `http://`, `https://` oder `mailto:`; jeder andere, darunter `javascript:` und `data:`, lehnt den
  ganzen Text ab. Ein Bild wird zu einem Link darauf, so lädt eine Nachricht nichts von anderswo.
- Steuerzeichen außer Zeilenumbruch und Tabulator werden abgelehnt, ebenso Bidi-Einbettungen, -Überschreibungen
  und -Isolierungen, die den Text dahinter umdrehen, Text, der nichts zeigt, und mehr als 32 ineinander
  verschachtelte Elemente, etwa Zitate in Zitaten. Für einen Titel gelten dieselben Regeln.

```rust
let sent = send(conversation, ada, NewMessage::text(Body::parse("Hi <@p:2>, **welcome**!")?)).await?;
```

| Funktion | Was sie tut |
|---|---|
| `send(conversation, author, NewMessage::text(body))` | Sendet eine Nachricht; `.in_thread_of(root)` antwortet in einem Faden, `.with_client_ref(key)` sendet sie einmal, wie oft der Client es auch wiederholt. `NewMessage::transcript(body)` hält fest, was in einem Gespräch gesagt wurde |
| `post_call(CallRecord::missed(id, caller, other, rang_at))` | Schreibt einen Anruf, den niemand annahm, in die Direktunterhaltung der beiden, einmal je `CallId`: eine Zeile mit der Zeit des Anrufs, ohne Verfasser, ungelesen nur für die angerufene Person. Von dem Anruf benachrichtigt die Anwendung selbst, nicht die Ereignisse und Webhooks des Chats. Gehört in einen Job in der Queue, nachdem die eigene Transaktion abgeschlossen ist |
| `edit(message, author, body)` | Der Verfasser ändert eine Nachricht; eine neue Erwähnung muss ein Mitglied nennen, eine bisherige bleibt |
| `delete(message, author)` | Der Verfasser löscht eine Nachricht: ein Grabstein ohne Text, Reaktionen, Pins und Lesezeichen behält ihren Platz |
| `react(message, member, emoji)`, `unreact(…)` | Eine Reaktion mit einem Emoji, höchstens 20 verschiedene je Mitglied und Nachricht |
| `mark_read(conversation, member, message)` | Ein Mitglied hat bis zu einer Nachricht gelesen; Lesen geht nie zurück |
| `pin(message, by)`, `unpin(…)`, `pins_of(conversation, member)` | Für alle Mitglieder angeheftete Nachrichten, höchstens 100 |
| `bookmark(message, member)`, `unbookmark(…)`, `bookmarks_of(member, before)` | Nachrichten, die ein Mitglied für sich aufhebt |
| `messages(conversation, member, Page::Latest)` | Eine Seite mit 50 Nachrichten samt Reaktionen und Dateien, ohne die Antworten in Fäden, in vier Abfragen; `Page::Before(id)` liest weiter zurück, `Page::After(id)` holt auf |
| `thread(root, member, page)` | Eine Nachricht und eine Seite ihrer Antworten, in vier Abfragen |
| `search(member, Search::words("rechnung"))` | Die Nachrichten mit den Wörtern in den Unterhaltungen des Mitglieds, die neuesten zuerst; siehe [Suche](#suche) |
| `delete_as_moderator(message, moderator)`, `add_members_as_moderator(…)`, `remove_member_as_moderator(…)` | Was eine Moderatorin tut, als Mitglied der Unterhaltung |
| `unread_of(member)` | Was die Glocke über alle Unterhaltungen eines Mitglieds zählt, wie es `Notify` der jeweiligen zulässt |

Jedes Mitglied hat drei Zähler: `unread_count`, die nicht gelöschten Nachrichten anderer nach der zuletzt gelesenen;
`unread_replies`, dasselbe für Antworten in Fäden; und `unread_mentions`, die davon, die es erwähnen. Senden, Löschen,
eine geänderte Erwähnung und Lesen halten sie Schritt. Vorerst zählt jedes Mitglied die Antworten aller Fäden; die
Antworten haben einen eigenen Zähler, damit „Faden folgen“ später entscheiden kann, welche zählen, ohne zu ändern, was
für die Nachrichten gespeichert ist.

## Was die Anwendung beantwortet

Die Routen fragen die Anwendung fünf Dinge, je ein Trait, das sie umsetzt:

| Trait | Übergeben mit | Was es beantwortet |
|---|---|---|
| `ChatAccount` | wer handelt: der Benutzer und das Konto eines Agenten | `member()`: wer handelt, eine Person oder ein Agent; `may(ChatAbility)`: `Use`, `CreateGroups`, `CreateChannels`, `MentionEveryone`, `Moderate`, `UseVoice` |
| `ChatUser` | der Kontotyp von `routes::<User>`, ein `ChatAccount`, das sich anmeldet | `type Account`: wer an einer signierten Adresse und über die Werkzeuge handeln darf; `account(member)`: dieses Konto, wo keine Sitzung es nennt |
| `ChatDirectory` | `ChatServiceProvider::directory` | die Profile von Mitgliedern, gebündelt, die Personen, die eine Erwähnung findet, wen eine Person in eine Unterhaltung holen darf, und wer noch von Änderungen hört (`who_may_hear`, alle, solange sie nichts anderes sagt) |
| `ChatContext` | `ChatServiceProvider::contexts` | wie ein Bezug gezeigt wird, wer daran teilhat und ob jemand, oder wer von mehreren auf einmal (`who_may_open`), seinen Kanal öffnen oder ihm beitreten darf |
| `ChatEvents` | `ChatServiceProvider::events` | eine neue Nachricht, die anderswo angekündigt wird, etwa als Push, an alle, die sie laut Einstellungen hören, in einem Queue-Job |

Bevor jemand in eine Unterhaltung kommt, fragen die Routen `ChatDirectory::reachable` einmal für alle: Wer nicht da
ist, gesperrt ist oder ein Agent, den die Person nicht nutzen darf, wird mit `422` unter `member` oder `members`
abgelehnt. Ohne Verzeichnis werden Mitglieder mit ihren Schlüsseln gezeigt, und niemand sonst kommt hinzu; ohne
Bezüge öffnet oder betritt niemand den Kanal eines Bezugs über die Routen; ohne Ereignisse bleibt es bei den eigenen
Kanälen des Chats.

## Routen

`routes::<User>` fügt JSON-Routen unter einem Präfix nach Wahl der Anwendung hinzu; `channels::<User>` autorisiert die
Kanäle des Chats in ihrer `routes/channels.rs`:

```rust
routing.web(|route| route.prefix("/chat").group(laravel_rust_chat::routes::<User>));
routing.channels(laravel_rust_chat::channels::<User>);
```

Jede Route antwortet einem Gast mit `401`, einem Konto, das den Chat nicht nutzen darf (`Use`), mit `403` und einem
Konto, das nicht Mitglied der Unterhaltung oder Nachricht im Pfad ist, mit `404` wie für eine, die es nicht gibt: All
das kommt, bevor die Eingabe gelesen wird, sodass niemand aus der Antwort auf seine Eingabe etwas erfährt, der es nicht
darf. Eine Eingabe, die nicht passt, antwortet mit `422` unter ihrem Feld.

| Route | Was sie tut |
|---|---|
| `GET /conversations?archive&after&after_activity` | Die Liste oder das Archiv, nach Schlüssel geblättert |
| `POST /directs`, `/groups`, `/channels` | Öffnet oder erstellt eine Unterhaltung; Gruppen brauchen `CreateGroups`, Kanäle `CreateChannels`. Der Kanal eines Bezugs (`context_kind`, `context_id`) braucht `ChatContext::may_open` und tritt ihm bei, wenn es ihn schon gibt |
| `GET /conversations/{c}` | Die Unterhaltung, der Platz des Kontos darin, ihre Mitglieder mit Profilen und ihr Bezug |
| `POST /conversations/{c}/join` | Tritt dem Kanal eines Bezugs bei, an dem die Anwendung das Konto teilhaben lässt; `404` für alles andere |
| `PUT /conversations/{c}/preferences`, `/draft`, `/read` | Eigene Einstellungen, Entwurf und Lesestand des Kontos |
| `POST /conversations/{c}/members`, `DELETE …/members/{member}` | Eine Besitzerin fügt Mitglieder hinzu oder entfernt sie; ein Mitglied tritt aus; eine Moderatorin entfernt eines |
| `POST /conversations/{c}/typing` | Sagt den anderen, dass das Konto tippt, höchstens 30-mal pro Minute; siehe [Echtzeit](#echtzeit) |
| `GET /conversations/{c}/messages?before&after`, `GET /messages/{m}/thread` | Seiten von Nachrichten und eines Fadens |
| `POST /conversations/{c}/messages` | Sendet eine Nachricht, als JSON oder als Formular mit `files[]`; `<@all>` braucht `MentionEveryone`, `voice=1` braucht `UseVoice` |
| `PUT`, `DELETE /messages/{m}` | Der Autor ändert oder löscht sie; eine Moderatorin, die Mitglied ist, löscht sie auch |
| `PUT`, `DELETE /messages/{m}/reactions/{emoji}`, `/pin`, `/bookmark` | Reaktionen, Pins und Lesezeichen |
| `GET /conversations/{c}/pins`, `GET /bookmarks?before` | Angeheftete Nachrichten und die Lesezeichen des Kontos |
| `GET /search?q&conversation&author&from&until&attachments&before` | Siehe [Suche](#suche) |
| `GET /unread` | Was die Glocke zählt: Unterhaltungen, Nachrichten und Erwähnungen |
| `GET /people?q` | Personen zum Erwähnen oder Hinzufügen, aus `ChatDirectory` |
| `GET /attachments/{a}` | Führt zur signierten Adresse einer Datei; siehe [Dateien](#dateien-und-sprachnachrichten) |
| `PUT`, `DELETE /status` | Der Status des Kontos; siehe [Status](#status) |
| `PUT`, `DELETE /conversations/{c}/archive` | Wem die Unterhaltung gehört oder wer moderiert, archiviert eine Gruppe oder einen Kanal für alle oder holt sie zurück |
| `DELETE /conversations/{c}` | Wer moderiert (`Moderate`), löscht eine Gruppe oder einen Kanal für alle |
| `GET /export` | Die eigenen Daten des Kontos als ein ZIP-Archiv (`Export`); siehe [Datenschutz](#datenschutz-dsgvo) |

## MCP-Werkzeuge

Mit dem Feature `mcp` gibt `mcp::tools::<User>(area)` die Werkzeuge des Chats an
[laravel-rust-mcp-access](https://crates.io/crates/laravel-rust-mcp-access), eines je Route: Ein KI-Agent der Anwendung
liest und schreibt im Chat mit seinem eigenen Token, als er selbst, mit den Rechten, die die Anwendung seinem Konto
gibt. Wer Tokens hält, implementiert `mcp::ChatHolder`, das das Konto nennt, das der Chat fragt, eine Person oder einen
Agenten:

```rust
impl ChatHolder for User {
    type User = User;

    fn chat_account(&self) -> Option<impl ChatAccount + '_> {
        Some(self)
    }
}

McpAccessServiceProvider::new(laravel_rust_chat::mcp::tools::<User>(Area::Chat))
```

Die Werkzeuge fragen `ChatAccount::may` des Kontos, nicht das Token. Lassen deine Tokens jemanden weniger tun als im
Browser, etwa einen Super-Admin, der seine Sonderrechte nur über ein Token hat, das ihm einen Bereich dafür öffnet,
dann antworte in `may` so, wie das Token der laufenden Anfrage ihn handeln lässt.
`laravel_rust_api_tokens::current_token()` gibt dieses Token, das des MCP-Aufrufs, und `None` in einer Anfrage ohne
Token, etwa im Browser:

```rust,ignore
use laravel_rust_api_tokens::current_token;

impl ChatAccount for User {
    fn member(&self) -> Member {
        // Eine Person ist `p:<id>`; ein Agent mit eigenem Konto wäre `Member::Agent(id)`.
        Member::Person(self.id)
    }

    async fn may(&self, ability: ChatAbility) -> laravel::Result<bool> {
        let permission = /* die Berechtigung für `ability` */;
        // Über ein Token die Sonderrechte nur mit dem Bereich `super_admin`; `permissions()` hält die der Rollen.
        if self.is_super_admin && current_token().await.is_none_or(|token| token.can(SUPER_ADMIN)) {
            return Ok(true);
        }
        Ok(self.permissions().await?.contains(permission))
    }
}
```

Ein Agent an einem Eingang (`McpEntrance`) von laravel-rust-mcp-access kommt ohne Token: `current_token()` ist für ihn
`None` wie im Browser, und diese Prüfung gäbe ihm die Sonderrechte. Lassen Sie sie dort weg, wo der `caller` Ihres
Eingangs den Inhaber baut, etwa mit `is_super_admin: false`; ein Agent handelt dann mit dem, was die Rollen der Person
geben.

Jedes Werkzeug fragt in dieser Reihenfolge, bevor es den Rest seiner Argumente liest: ob der Inhaber den Chat nutzen
(`Use`) und tun darf, was das Werkzeug tut (`CreateGroups`, `CreateChannels`), und ob er Mitglied der Unterhaltung ist,
die es nennt; eine Nachricht oder eine Datei wird mit ihrer Unterhaltung genannt. Wer nicht darf, hört den Grund, wie
ihn die Routen nennen, etwa dass nur ein Eigentümer die Mitglieder ändert, oder „das darfst du nicht“, wo die Ablehnung
keinen Grund nennt; wer kein Mitglied ist, hört „nicht gefunden“. Ein Werkzeug, das etwas ändert, sperrt seine
Unterhaltung als Erstes in seiner Transaktion, bevor die Anwendung etwas gefragt wird, damit es wie die Routen auf eine
andere Änderung an ihr wartet; wer eine direkte Unterhaltung oder den Kanal eines Kontexts öffnet, wartet zuerst, wie
jedes Öffnen, bis er an der Reihe ist, siehe [Regeln, die jede Änderung einhält](#regeln-die-jede-änderung-einhält).

| Werkzeuge | Was sie tun |
|---|---|
| `chat_conversations_list`, `chat_conversation_get`, `chat_messages_list`, `chat_thread_get`, `chat_pins_list`, `chat_bookmarks_list`, `chat_search`, `chat_unread`, `chat_people` | Lesen wie die Routen |
| `chat_direct_open`, `chat_group_create`, `chat_channel_open`, `chat_channel_join`, `chat_members_add`, `chat_member_remove`, `chat_preferences_set`, `chat_draft_save`, `chat_read_mark`, `chat_typing` | Unterhaltungen und der eigene Platz darin |
| `chat_message_send`, `chat_message_edit`, `chat_message_delete`, `chat_react`, `chat_unreact`, `chat_pin`, `chat_unpin`, `chat_bookmark`, `chat_unbookmark` | Nachrichten; ein `client_ref` lässt erneutes Senden die Nachricht finden |
| `chat_status_set`, `chat_status_clear` | Der Status des Inhabers, wie `PUT` und `DELETE /status` |
| `chat_conversation_archive`, `chat_conversation_unarchive`, `chat_conversation_delete` | Archiviert eine Gruppe oder einen Kanal für alle, holt sie zurück oder löscht sie, wie die Routen |
| `chat_export` | Die eigenen Daten des Inhabers als JSON (`Export`), mit einer Adresse, die das ZIP-Archiv mit seinen Dateien in den nächsten fünf Minuten lädt |
| `chat_message_append` | Hängt Text an die eigene Nachricht in den ersten zwei Minuten nach dem Senden, für eine Antwort, die gestreamt wird: Jeder Teil erreicht die Mitglieder sofort als `MessageAppended` und zählt als eine ungelesene Nachricht |
| `chat_attachment_get` | Name, Typ und Größe einer Datei, mit einer Adresse, die sie in den nächsten fünf Minuten lädt, solange der Inhaber den Chat noch nutzen darf (`Use`) und Mitglied ist |
| `chat_attachment_upload_url` | Eine Adresse, die in den nächsten fünf Minuten eine Nachricht mit Dateien sendet, als Formular mit `files[]`; sie ist für den Inhaber und die Unterhaltung signiert; beim Senden muss er noch Mitglied sein und den Chat nutzen dürfen (`Use`), und `<@all>` und Sprache brauchen das Recht beim Ausstellen und beim Senden; ein zweites Senden an sie antwortet mit der Nachricht, die sie gesendet hat |

Eine Datei geht nie selbst durch MCP: Ihre Adressen sind für ein Mitglied signiert, etwa `p:12` oder `a:3`, und brauchen
keine Sitzung; `ChatUser::account` findet das Konto, das sie nennen, und wer inzwischen gegangen ist, wird abgewiesen.
Eine Anwendung, deren KI-Agenten eigene Konten haben, etwa Dienstkonten, macht `ChatUser::Account` zu einem Typ, der
beides sein kann, damit die Adresse eines Agenten als der Agent sendet und lädt. Die Beschreibung eines Werkzeugs kommt
in der Sprache, die `McpHolder::speaking` setzt.

## Webhooks

Mit dem Feature `webhooks` sendet `ChatServiceProvider::webhooks(SignedWebhooks::new(subscribers))` die Ereignisse des
Chats an Endpunkte, die die Anwendung nennt, signiert, wie [Standard Webhooks](https://www.standardwebhooks.com) es
verlangt: Der Dienst eines KI-Agenten hört von einer Nachricht für ihn, antwortet über die MCP-Werkzeuge und braucht
sonst nichts von der Anwendung.

| Typ | Für wen |
|---|---|
| `chat.message.created`, `chat.mention` | Jedes Mitglied, das seine Einstellungen von einer neuen Nachricht hören lassen; `chat.mention`, wenn sie es erwähnt |
| `chat.member.added`, `chat.member.removed` | Das Mitglied, das einer Unterhaltung hinzugefügt wurde, oder das sie verließ oder entfernt wurde |

Der Body ist `{"type", "timestamp", "data"}`, mit den Headern `webhook-id` (bei jedem Versuch derselbe),
`webhook-timestamp` und `webhook-signature` (`v1,` und der HMAC-SHA256 in Base64). `data` enthält die Unterhaltung,
das Mitglied und bei einer Nachricht die Nachricht, wie das Mitglied sie beim Senden liest: Eine inzwischen gelöschte
Nachricht oder ein inzwischen gegangenes Mitglied wird nicht gemeldet.

Die Anwendung implementiert `WebhookSubscribers`: die Endpunkte von Mitgliedern in einem Aufruf, und jeden Endpunkt mit
URL und `WebhookSecret` erst beim Senden, damit der Chat kein Geheimnis aufbewahrt, auch nicht in seiner Queue; und
was geschieht, wenn ein Endpunkt `410 Gone` antwortet. Jedes Ereignis geht in einem eigenen Job, `chat.webhook`, an
jeden Endpunkt: `2xx` nimmt es an; `429`, `5xx`, eine Zeitüberschreitung nach 15 Sekunden oder keine Antwort wird nach
10 Sekunden, einer Minute, 5 und 30 Minuten, 2 und 6 Stunden erneut versucht, oder nach einem `Retry-After` bis zu 6
Stunden, insgesamt achtmal; jede andere Antwort wird aufgegeben.

Der Chat sendet nur über HTTPS an einen Host im öffentlichen Internet: Eine Adresse aus den eigenen Netzen des Servers
(Loopback, privat, link-lokal wie `169.254.169.254`, geteilt, deren IPv6-Formen) wird abgewiesen, ein Hostname wird
beim Auflösen geprüft, und die Verbindung nutzt die geprüften Adressen, sodass ein Name, der einen Moment später
woandershin zeigt, nichts Neues erreicht. Keine Weiterleitung wird verfolgt, kein Proxy gefragt.
`SignedWebhooks::allow_private_networks` hebt das für einen Test oder einen Entwicklungsrechner auf.

## Echtzeit

| Kanal | Wer zuhören darf | Was er trägt |
|---|---|---|
| `private-chat.members.person.{id}` | Nur diese Person, solange sie den Chat nutzen darf | Alles aus ihren Unterhaltungen: Nachrichten, Änderungen, Löschungen, Transkripte, Reaktionen, Pins, Mitglieder, Tippen; `ReadUpTo`, wie weit sie gelesen hat; und der Status derer, die eine Unterhaltung mit ihr teilen, und ob sie online sind |

Eine Unterhaltung hat keinen eigenen Kanal. Reverb prüft nur beim Abonnieren, wer zuhören darf: Ein Mitglied, das
ausgetreten ist oder entfernt wurde, hörte den Kanal einer Unterhaltung auf einer noch offenen Seite weiter. Deshalb
liest jede Änderung die Mitglieder der Unterhaltung nach ihrer Sperre und geht an deren eigene Kanäle; wer vorher
gegangen ist, ist nicht darunter und hört nichts mehr, wie lange seine Seite auch offen bleibt. Das kostet einen Aufruf
an Reverb je 100 Mitglieder; eine Gruppe von 100 maß im 95. Perzentil 2 ms mehr als ein Kanal. Wer eine Unterhaltung
offen hat, sieht so auch niemand, was verriete, wer was gelesen hat. Einen Kanal aller, die online sind, gibt es auch
nicht: Seine Mitglieder sähen alle, die zuhören.

Dasselbe gilt für ein Konto, das abgeschaltet wurde oder das Recht verlor, den Chat zu nutzen, während seine Seite
offen bleibt: Reverb hält die Verbindung, weil es nur beim Abonnieren fragt, und Reverbs Aufruf, der die Verbindungen
eines Nutzers beendet, erreicht nur Mitglieder eines Presence-Kanals. `ChatDirectory::who_may_hear` sagt deshalb für
alle Mitglieder einer Änderung auf einmal, wer noch davon hört; der Chat sendet an niemanden, den sie weglässt, und die
offene Seite hört nichts mehr: keine Nachricht, keinen Namen, keinen Status, nicht einmal, dass sie aus einer
Unterhaltung genommen wurde. Eine neue Nachricht wird ihr auch nicht angekündigt, weder über `ChatEvents` noch als
Webhook. Sie läuft in der Transaktion der Änderung und sollte deshalb ein Lesezugriff sein.

Tippen läuft über den Server, `POST /conversations/{c}/typing`, der `Typing` mit dem Mitglied aus der Sitzung an die
anderen Mitglieder sendet und nichts speichert; ein Browser kann nicht im Namen eines anderen tippen. Die Glocke einer
Anwendung ist eine Live Prop auf dem eigenen Kanal der Person, die `unread_of` neu lädt, wenn ein `MessageSent`
ankommt. Eine Nachricht im Broadcast trägt ihren `client_ref`, den Schlüssel, unter dem die Seite ihres Autors sie
gesendet hat, damit diese Seite ersetzen kann, was sie beim Senden zeigte; allen anderen nützt der Schlüssel nichts,
er findet nur die eigenen Nachrichten des Autors.

Der Chat schickt nichts von Browser zu Browser: Reverb läuft mit `REVERB_APP_ACCEPT_CLIENT_EVENTS_FROM=none`. Von sich
aus lässt Reverb Abonnenten flüstern, und auf einem privaten Kanal kann es den Absender nicht nennen, an der Drossel
vorbei.

Ein Kanal hebt nichts für die auf, die nicht zuhören: Eine Seite holt mit
`GET /conversations/{c}/messages?after={last}` auf, sobald Reverb ihr Abonnement bestätigt, beim ersten Mal für das,
was zwischen dem Aufbau der Seite am Server und dem Abonnement gesendet wurde, und wieder nach einem Neustart von
Reverb oder einem abgerissenen Netz. `{last}` ist die letzte Nachricht, die der Server der Seite aufgelistet hat, nicht
die neueste, die sie zeigt: Die eigene, geschrieben, während die Seite nicht zuhörte, kann neuer sein als eine verpasste.
Die Seiten von `chat:ui` tun das für die offene Unterhaltung, lesen die neuesten Antworten des offenen Fadens und die
Liste neu und behalten den Faden und die älteren Nachrichten, die sie zeigten; `ConversationPanel` holt seine
Unterhaltung ebenso nach. Nach mehr als zehn Seiten seit dem letzten Nachholen beginnt die Unterhaltung wieder bei
ihrer neuesten Seite, und die älteren werden auf Wunsch gelesen. Eine Unterhaltung,
die sie beim Zuhören öffnen, holen sie ebenso nach, wenn die Liste von einer neueren Nachricht weiß, als der Server für
sie las.

Eine Übertragung, die mehr als `BROADCAST_TEXT_BYTES` (4 000 Bytes) einer Nachricht oder Abschrift trüge, lässt Text,
Dokument, Abschrift und den `body` der Nachricht weg und sagt `"abridged": true`: Reverb nimmt in einem Aufruf von Haus
aus 10 000 Bytes (`REVERB_MAX_REQUEST_SIZE`), der Text einer Nachricht darf 8 000 Zeichen haben und eine Abschrift mehr.
Eine Seite, die so eine hört, liest die Nachricht über die Routen; Listener und Webhooks bekommen das ganze Ereignis.

## Status

Ein Mitglied sagt, wie erreichbar es ist: `available`, `busy`, `away` oder `do_not_disturb`, mit einer Notiz von einer
Zeile und höchstens 80 Zeichen und, wenn es mag, dem Zeitpunkt, an dem er endet (`until`, der in der Zukunft liegen
muss). `PUT /status` setzt ihn und antwortet mit ihm, `DELETE /status` nimmt ihn zurück und antwortet mit `204`;
beide senden `StatusChanged` auf den eigenen Kanal des Mitglieds und die Kanäle derer, die eine Unterhaltung mit ihm
teilen. Ein Status ist kein Verzeichnis: Nur das Mitglied und wer eine Unterhaltung mit ihm teilt, sehen ihn, auf der
Seite und in `statuses_for`; sonst erfährt niemand, dass einer gesetzt ist. Für die Notiz gelten die Regeln für den
Text einer Nachricht: Ein Zeichen, das Text umdreht, oder ein Steuerzeichen ergibt `422`.

Die Seite von `chat:ui` zeigt eine Erreichbarkeit als Punkt allein in den Tokens des Themes, den auch ohne Farbe die
Form unterscheidet: erreichbar gefüllt in `primary`, abwesend ein Ring in `primary`, beschäftigt gefüllt in
`destructive`, nicht stören `destructive` mit einem Balken, offline ein Ring in `muted-foreground`. Wer den Bildschirm
vorlesen lässt, hört den Namen.

### Wer online ist

Ob ein Mitglied online ist, folgt der Regel seines Status: Nur es selbst und wer eine Unterhaltung mit ihm teilt,
erfahren es, in `online_of` und als `PresenceChanged` auf ihren eigenen Kanälen; eine Liste aller, die online sind, gibt
es nicht. Eine Seite, die zu sehen ist, sagt es mit `PUT /presence` alle 30 Sekunden und sofort, wenn sie wieder zu
sehen ist; eine verborgene Seite sagt nichts. Das Mitglied ist `ONLINE_SECONDS` (2 Minuten) nach dem Herzschlag online,
der geschrieben wurde, und ein Herzschlag wird höchstens einmal in `BEAT_SECONDS` (einer Minute) geschrieben und
weitergesagt: Eine Seite, die den ganzen Tag offen ist, kostet ein Schreiben und einen Broadcast pro Minute. Wird die
Seite geschlossen, sagt sie es mit `DELETE /presence`, und wer von dem Mitglied hört, sieht es sofort offline; sonst
läuft seine Zeit ab. Eine andere Seite des Mitglieds, die zu sehen ist, hört das und schlägt sofort, sodass es online
bleibt, wenn einer von zwei Tabs geschlossen wird. Auch ein Abschied zählt höchstens einmal pro Minute, und der
Herzschlag danach wird sofort geschrieben: Eine Seite, die kommt und geht, wird höchstens dreimal pro Minute
weitergesagt. `PresenceChanged` sagt mit `at`, wann die Seite es gesagt hat: Broadcasts können in anderer Reihenfolge
ankommen, und die Seite behält danach das Neueste, sodass ein Abschied, der nach dem später geschriebenen Herzschlag
ankommt, nichts ändert. Beide Routen nehmen zusammen 10 Aufrufe pro Minute an. Die Tabelle hält eine Zeile je Mitglied,
wann es zuletzt zu sehen war und sich zuletzt verabschiedet hat, und keinen Verlauf. Ein Agent hat keine Seite und ist
nie online; ein MCP-Werkzeug dafür gibt es nicht.

Der Herzschlag wird über den Broadcaster weitergesagt, in der Queue: Lass eine laufen. Mit der Queue `sync` scheitert
bei ausgefallenem Broadcaster jeder Herzschlag, der geschrieben wird, so wie das Senden einer Nachricht; die Seite sagt
es mit einem Toast für ihre ganze Lebensdauer, nicht jede Minute.

## Dateien und Sprachnachrichten

Eine Nachricht hat bis zu 10 Dateien zu je höchstens 25 MB; `Uploads` ändert beides und die Disk, `local`, wenn die
Anwendung nichts sagt. Das Formular wird ganz gelesen, und die Route prüft Anzahl und Größe der Dateien, bevor sie eine
behält, mit `422` unter `files`: Ein Browser erfährt so den Grund, wo eine Antwort vor dem Lesen des Bodys für ihn wie
eine abgebrochene Verbindung aussieht. Der Typ einer Datei wird aus ihrem Inhalt gelesen, nie aus ihrem Namen, und ihr
Name hat höchstens 255 Zeichen ohne Steuerzeichen oder Text, der sich umdreht. Gespeichert wird sie unter einem
zufälligen Namen auf einer Disk, die nicht öffentlich ist.

`GET /attachments/{a}` führt ein Mitglied zu einer Adresse, die für es signiert ist und fünf Minuten gilt. Diese
Adresse gibt die Datei nur derselben Person, solange sie Mitglied ist: Bilder (PNG, JPEG, GIF, WebP) und Aufnahmen
(WebM und MP4, wie Browser sie aufnehmen, Ogg, Opus, MP3, M4A, AAC, WAV) im Browser, jede andere Datei, SVG und HTML
eingeschlossen, als Download vom Typ `application/octet-stream`, immer mit `nosniff`,
`Content-Security-Policy: sandbox` und `Cache-Control: private, no-store`. Eine Seite, die eine lange Aufnahme
abspielt, holt nach fünf Minuten eine frische Adresse. Wird eine Nachricht gelöscht, werden ihre Dateien gelöscht.

Der Chat löscht nur die Dateien seiner Nachrichten, jede über den Pfad, der mit ihr gespeichert ist, und sucht nie auf
einer Disk nach anderen: die Dateien hochgeladener Formulare, unter `chat/` mit zufälligem Namen, und die Dateien, die
eine Anwendung mit `NewAttachment::stored` übergibt. Eine solche Datei gehört von da an dem Chat und geht mit ihrer
Nachricht; eine Datei, die die Anwendung selbst behält, übergibt sie deshalb als Kopie. Auf der Disk dürfen auch die
eigenen Dateien der Anwendung liegen, `local` eingeschlossen.

Eine Sprachnachricht ist eine Aufnahme, ohne Text. Mit einem `Transcriber`, `ChatServiceProvider::transcribe_with`,
gibt ein Queue-Job sie nach dem Senden an den Spracherkennungsdienst der Anwendung, behält den Text bei der Datei,
macht ihn durchsuchbar und sendet `MessageTranscribed`; er versucht es fünfmal. Ohne einen haben Sprachnachrichten
kein Transkript.

Eine Seite, die aufnimmt, sagt, wie lang die Aufnahme ist, `duration_ms` neben `voice=1`, höchstens eine Stunde; eine
Aufnahme, die ein Browser macht, sagt es nicht selbst. Der Anhang zeigt es als `duration_ms`, nichts, wenn es fehlte.

## Suche

`search(member, Search::words(…))` findet Nachrichten über ihre Wörter und Dateinamen, eine Sprachnachricht über ihr
Transkript, in den Unterhaltungen, deren Mitglied das Mitglied jetzt ist, ohne gelöschte Nachrichten: 50 auf einmal,
die neuesten zuerst, die nächste Seite mit `.before(last)`. Filter: `.in_conversation`, `.by(author)`, `.sent_after`,
`.sent_before`, `.with_files()`. Auf PostgreSQL werden die Wörter auf Deutsch gefunden, mit ihren Formen (`Rechnungen`
findet `Rechnung`) und wie eine Suchmaschine sie liest (`"…"`, `or`, `-`), über einen GIN-Index; MySQL und MariaDB
finden ganze Wörter über ihren Volltext-Index; SQLite findet jedes Wort als Teil eines Wortes.

## Seiten

Mit dem Feature `ui` antworten `GET /` unter dem Präfix des Chats und `GET /conversations/{c}` einem Browser mit der
Seite des Chats, mit Inertia gerendert: die Liste der Unterhaltungen mit Status und Ungelesen-Zählern, die offene
Unterhaltung mit ihrem Verlauf, Fäden in einem Seitenfeld, Suche, Pins, Lesezeichen, Entwürfe, der eigene Status und
Sprachnachrichten. Ein Client, der JSON verlangt, bekommt weiter JSON. Auf dem Handy nehmen Liste und offene
Unterhaltung abwechselnd den Bildschirm ein.

`laravel chat:ui` nach der Installation und nach jedem Update ausführen: Es schreibt die Seiten nach
`resources/js/pages/vendor/chat` und `resources/js/vendor/chat`, ersetzt, was eine frühere Version schrieb, und Vite
baut sie mit den eigenen Seiten. Die Dateien einchecken. Der Befehl ersetzt und entfernt nur Dateien, die mit seiner
Zeile `// Generated by laravel-rust-chat …` beginnen, und nennt eine shadcn/ui-Komponente, die die Seiten brauchen und
der Anwendung fehlt, bevor er etwas schreibt: `avatar`, `badge`, `button`, `checkbox`, `dialog`, `dropdown-menu`,
`empty`, `field`, `input`, `select`, `sheet` und `textarea`. `assert_ui_current` in einem Test der Anwendung schlägt
fehl, wenn die Dateien älter als das Crate sind. Die Seiten lesen ihre Props aus `@/wayfinder/pages`, das
`laravel wayfinder:generate` aus den Rust-Typen des Crates schreibt, deren Namen mit `Chat` beginnen; es nach
`laravel chat:ui` ausführen. Was die Routen neben den Props als JSON antworten, steht in `vendor/chat/answers.ts`, das
ein Test des Crates bei den Rust-Typen hält.

Neue Nachrichten, Änderungen, Reaktionen, Abschriften, Tippen, Status und wer online ist, kommen über den eigenen Kanal
an (siehe [Echtzeit](#echtzeit)), mit
[`@laravel/echo-react`](https://www.npmjs.com/package/@laravel/echo-react), das `laravel-echo` mitbringt, und
[`pusher-js`](https://www.npmjs.com/package/pusher-js) für Reverbs Protokoll. Beide stehen unter MIT, werden von
Laravel und Pusher gepflegt und sind, was die Broadcasting-Anleitung des Frameworks verwendet; die Seiten brauchen sie,
weil sonst nichts in einer Inertia-Anwendung Reverb zuhört. In die Anwendung aufnehmen und Echo einmal einrichten, wo
die Anwendung startet:

```shell
npm install @laravel/echo-react pusher-js
```

```ts
import { socketId } from '@inertiajs/react';
import { configureEcho, echo } from '@laravel/echo-react';

configureEcho({
    broadcaster: 'reverb',
    key: import.meta.env.VITE_REVERB_APP_KEY,
    wsHost: import.meta.env.VITE_REVERB_HOST,
    wsPort: Number(import.meta.env.VITE_REVERB_PORT),
    wssPort: Number(import.meta.env.VITE_REVERB_PORT),
    forceTLS: import.meta.env.VITE_REVERB_SCHEME === 'https',
    enabledTransports: ['ws', 'wss'],
});
socketId.resolveUsing(() => echo().socketId());
```

Die Seiten hören auf die Namen, unter denen der Server sendet, so wie sie sind, welchen Namespace die Anwendung Echo
auch gibt. Eine Anwendung
mit laravel-rust-security-headers erlaubt in ihrer Richtlinie die Adresse von Reverb,
`.allow(Directive::ConnectSrc, Source::host("wss://reverb.example.com"))`, und das Mikrofon für Sprachnachrichten,
`.permissions_policy(PermissionsPolicy::strict().allow(Feature::Microphone, Allow::SelfOrigin))`: Die strengen
Vorgaben verweigern beides, und die Seite hört dann nichts oder bietet keine Aufnahme an.

Jede Änderung antwortet mit einem Toast, ein Fehler immer, bis auf vier, deren Ergebnis sofort im Verlauf zu sehen ist:
Senden, eine Reaktion, Lesen und das Speichern eines Entwurfs. `vendor/chat/toasts.ts` enthält die Texte der Toasts,
für die Stelle, an der die Anwendung ihre Toasts zeigt. Der Wortlaut der Seiten kommt auf Deutsch und Englisch
(`vendor/chat/i18n`); jeder Text lässt sich unter demselben Schlüssel in den gemeinsamen Übersetzungen der Seiten
überschreiben. Eine Ablehnung des Servers kommt in der Sprache der Anfrage. Ohne das Feature bringt das Crate kein
Inertia und kein TypeScript mit; das Feature `typescript` allein gibt den Typen `ts_rs::TS`.

### Eigene Aktionen und der Chat auf eigenen Seiten

Eigene Aktionen kommen in den Kopf der offenen Unterhaltung, etwa einen Anruf dort zu starten, mit `ChatSlots` aus
`vendor/chat/slots`, in einem eigenen Layout um die Seite des Chats. `callBack` steht neben einem Anruf, den die
lesende Person verpasst hat (`post_call`), nicht neben einem eigenen:

```tsx
<ChatSlots.Provider
    value={{
        conversationActions: (conversation) => <StartCall conversation={conversation.id} />,
        callBack: (conversation) => <CallBack conversation={conversation.id} />,
    }}
>
    {children}
</ChatSlots.Provider>
```

Eine eigene Seite zeigt eine Unterhaltung neben ihrem Inhalt mit `ConversationPanel` aus `vendor/chat/embedded`: Verlauf
und Eingabe, ohne Liste, Pins und Einstellungen; ein Faden öffnet sich auf der Seite des Chats in einem eigenen Tab. Der
Handler der Seite liest, was das Panel braucht, mit `laravel_rust_chat::embedded(&user, conversation)` (`404` für wer
nicht Mitglied ist) und gibt es als Prop weiter, deren Typ `ChatEmbedded` heißt. Das Panel hört den eigenen Kanal mit
dem Echo, das die Anwendung eingerichtet hat, und holt Verpasstes nach wie die Seite des Chats.

### Ohne Verbindung

Die Seite behält, was sie zeigt, in der IndexedDB des Browsers, nur für die lesende Person: die neuesten 30
Unterhaltungen der Liste und die neuesten 50 Nachrichten jeder der 10 zuletzt geöffneten Unterhaltungen, ohne Dateien
und Ton. Erreicht sie den Server nicht, sagt die Seite das über der Liste, zeigt, was sie behalten hat, und öffnet eine
behaltene Unterhaltung, ohne den Server zu fragen. Ein Text, der dann geschrieben wird, wartet im Browser unter dem
Schlüssel, mit dem er gesendet wird, und geht raus, sobald der Server wieder antwortet: sofort, wenn der Browser wieder
online ist, und nach einer Weile erneut, solange er es nicht ist. Der Schlüssel sorgt dafür, dass er einmal ankommt,
auch nach einer verlorenen Antwort. Dateien und Sprachnachrichten brauchen eine Verbindung. Was wartet, steht unter den
Nachrichten und in der Liste und lässt sich zurückziehen; was der Server ablehnt, wartet mit dem Grund, bis es verworfen
wird. Eine Nachricht, die in einem Faden geschrieben wurde, dessen erste Nachricht inzwischen gelöscht ist, wartet in
der Unterhaltung und lässt sich stattdessen in die Unterhaltung senden. Nachrichten gehen in der Reihenfolge raus, in
der sie geschrieben wurden, auch zwei aus derselben Millisekunde. Nur einer der Tabs der lesenden Person sendet zur
Zeit; ist die Sitzung abgelaufen, hört das Senden auf, und die Seite führt zur Anmeldung. Ein Tab, dessen Person sich
anderswo abgemeldet hat oder nach der sich jemand anders angemeldet hat, behält das Geschriebene im Feld, sagt es und
wird neu geladen. Ohne Verbindung zeigt die Seite niemanden sonst als online oder offline: Sie weiß es nicht. Der eigene
Status der lesenden Person sagt „Offline“, was sie ist, und lässt sich erst wieder setzen, wenn die Verbindung zurück
ist.

Die Seite des Chats liest, behält und sendet nichts, bevor sie das Behaltene der lesenden Person zugeordnet hat: Was ein
anderes Mitglied, niemand Bekanntes oder sie selbst vor zu langer Zeit behalten hat, vergisst sie zuerst. Jedes
Schreiben prüft den Eigentümer erneut, sodass ein nach dem Abmelden offener Tab nichts mehr behält, und jede wartende
Nachricht nennt, wer sie geschrieben hat, und geht nur für diese Person raus.

Was behalten wird, gehört einem Mitglied. Rufe `keepChatOnlyFor` aus `vendor/chat/offline` auf jeder Seite mit dem
angemeldeten Mitglied auf, auch auf der Anmeldeseite, mit `null`, wenn niemand angemeldet ist, und
`forgetChatInThisBrowser` beim Abmelden; `unsentCount` sagt vorher, wie viele Nachrichten damit verloren gingen.
Antwortet die Anwendung auf das Abmelden mit `Clear-Site-Data: "cache", "storage"`, ist es auch dann weg, wenn das
Skript der Seite es nicht kann. Was 14 Tage nicht genutzt wurde, verschwindet.

Eine Unterhaltung ohne Verbindung zu öffnen braucht die Seite selbst: Ein Service Worker der Anwendung beantwortet einen
Seitenaufruf der Routen des Chats aus seinem Cache, wenn das Netz ausfällt. Die Seiten bringen keinen mit, weil eine
Anwendung einen Service Worker für alle ihre Seiten hat. Eine behaltene Kopie der Seite dient jeder Adresse des Chats:
Die Seite öffnet die Unterhaltung, die die Adresse des Browsers nennt, aus dem Behaltenen, unter welcher Adresse die
Kopie auch genommen wurde, und die Liste bei einer, die sie nicht behalten hat. Der Worker der Anwendung markiert die
Kopie, die er ausliefert, mit `<meta name="chat-offline-copy">` im Kopf: Die Seite beginnt dann mit dem Behaltenen, auch
wenn der Browser ein Netz hat, der Server aber nicht antwortet. Ohne die Marke beginnt sie so nur, wenn der Browser kein
Netz hat. Eine Seite, die der Server geliefert hat, behält, was sie geladen hat, wenn die Verbindung später wegfällt.

## Datenschutz (DSGVO)

Der Chat behält die Nachrichten einer Person nur, solange er sie braucht, sagt jeder Person, was er von ihr hält, und
vergisst ein Konto, das es nicht mehr gibt. Jedes davon meldet sich mit einem Ereignis, aus dem die Anwendung ihr
Protokoll schreibt.

**Löschfristen.** `laravel chat:prune` löscht, was fällig ist, und der Provider plant es täglich um 03:00 ein; der
Scheduler der Anwendung muss also laufen (`laravel schedule:run` jede Minute oder `schedule:work`). Ein Faden einer
Direktnachricht, einer Gruppe oder eines Kanals ohne Bezug wird 24 Monate nach seiner letzten Nachricht gelöscht, mit
seinen Antworten, Dateien, Erwähnungen, Reaktionen, Anheftungen und Lesezeichen; eine für alle archivierte Unterhaltung,
auch der Kanal eines Bezugs, 12 Monate nach dem Archivieren, und eine, die ohne Nachrichten bleibt, ebenso, und eine
ohne Bezug, in der kein Mitglied mehr ist, wie es eine vor Version 0.3.1 verlassene sein kann. Der Kanal eines Bezugs
behält seine Nachrichten, bis er archiviert wird; das tut `archive_context`, wenn die Anwendung den Bezug schließt, etwa
ein Projekt. `ChatServiceProvider::retention(Retention { months_after_last_message, months_after_archived })` ändert die
Monate. Jeder Lauf geht 500 Fäden auf einmal an, eine Transaktion je Unterhaltung, und sagt mit `ChatPruned`, was er
gelöscht hat.

**Für alle archivieren und löschen.** `archive` lässt wen, dem sie gehört, `archive_as_moderator` wen, der moderiert,
eine Gruppe oder einen Kanal archivieren: Sie wandert ins Archiv jedes Mitglieds, niemand sendet, ändert, reagiert,
heftet an, fügt Mitglieder hinzu oder tritt bei (`CONVERSATION_ARCHIVED`), Lesen, Löschen und Verlassen gehen weiter,
und `unarchive` holt sie zurück. Den Kanal eines Bezugs holt das nur zurück, solange, wer ihn zurückholt, den Bezug
öffnen darf, wie `ChatContext::may_open` sagt: Einer, der archiviert wurde, weil sein Eintrag gelöscht ist, bleibt im
Archiv (`CHANNEL_STAYS_ARCHIVED`), es sei denn, die Anwendung holt ihn mit `unarchive_context` zurück. `archive_context`
und `unarchive_context` nehmen zuerst die Sperre, die alle Eröffnungen teilen: Eine Eröffnung des Kanals, die zur selben
Zeit läuft, endet vorher, und ihr Kanal wird mit archiviert. Eine Direktnachricht bleibt; jedes Mitglied archiviert sie
nur für sich (`DIRECT_STAYS`). `delete_conversation` löscht eine Gruppe oder einen Kanal mit allen Nachrichten und
Dateien, für wen, der moderiert; die Seite fragt vorher. Gehört werden sie als `ConversationArchived`,
`ConversationUnarchived` und `ConversationDeleted`. Verlässt das letzte Mitglied eine Gruppe oder einen Kanal ohne
Bezug, kann niemand mehr jemanden hineinholen und niemand die Unterhaltung mehr lesen: Sie wird sofort ganz gelöscht,
mit Nachrichten und Dateien, gehört als `ConversationAbandoned`.

**Auskunft und Übertragbarkeit (Art. 15 und 20).** `export` sammelt die eigenen Daten eines Mitglieds: seine Plätze in
Unterhaltungen, auch verlassene; die Nachrichten, die es geschrieben und nicht gelöscht hat, mit ihren Dateien; seine
Anrufe und die an es, ohne wer die andere Person war; wo es erwähnt wurde, mit dem Text der erwähnenden Nachricht, aber
ohne deren Verfasser; seine Reaktionen, Lesezeichen und seinen Status. Antworten und Reaktionen anderer und die
Mitglieder einer Unterhaltung bleiben draußen, wie es die Rechte anderer verlangen (Art. 15 Abs. 4). `Export::into_zip`
streamt es als ein ZIP-Archiv, `export.json` und `files/{id}-{name}`, mit höchstens einer Datei im Speicher. Jede Person
exportiert nur ihre eigenen Daten, mit dem Recht `Export`: auf der Seite (`GET /export`), über `chat_export` oder, für
jemanden, der sich nicht mehr anmeldet, mit `laravel chat:export --person {id} --to {datei}`. Jeder Export wird als
`ChatExported` gehört, der auf der Konsole mit `on_the_console`.

**Löschung (Art. 17).** Wird ein Konto gelöscht, beendet die Anwendung seine Sitzungen und Tokens und schickt dann
`ForgetMember::new(member)` los oder ruft `forget_member` auf. Das Mitglied wird zuerst aus jeder Unterhaltung genommen,
sodass eine Nachricht, die es währenddessen noch sendet, abgelehnt oder mit dem Rest vergessen wird. Seine Nachrichten
werden zu Grabsteinen eines gelöschten Kontos, ohne Verfasser, Text und Dateien, ebenso die Zeilen seiner Anrufe, sodass
die Fäden, zu denen sie gehörten, lesbar bleiben; seine Erwähnungen, Reaktionen, Anheftungen, Lesezeichen, Entwürfe,
Einstellungen, sein Status und seine Anwesenheit werden gelöscht, ebenso Reaktionen, Anheftungen und Lesezeichen anderer
auf seinen Nachrichten. Von jeder Mitgliedschaft bleibt ein leerer Platz, als vergessen markiert, sodass `sync_channel`
es nie wieder aufnimmt, auch solange `ChatContext::members` es noch nennt; gelöschte Konten lässt man dort trotzdem aus,
weil ein später geöffneter Kanal sie aufnähme. Eine Unterhaltung ohne Besitzer geht an das Mitglied, das ihr zuerst
beigetreten ist. Ist in einer Direktnachricht, einer Gruppe oder einem Kanal ohne Bezug niemand mehr, wird die
Unterhaltung ganz gelöscht, weil niemand sie mehr lesen könnte, und als `ConversationAbandoned` gehört; der Kanal eines
Bezugs bleibt, weil die Anwendung Mitglieder zurückholen kann. Wo andere es erwähnt haben, bleibt der Text, wie er
geschrieben wurde, und die Seite nennt es „Gelöschtes Konto“ (`Message::forgotten`); eine solche Nachricht lässt sich
weiter bearbeiten. Es geht 500 Nachrichten auf einmal an, darf erneut laufen, wobei es zu Ende bringt, was ein
gescheiterter Lauf übrig ließ, und wird von den Mitgliedern als `MessagesForgotten`, von der Anwendung als
`MemberForgotten` gehört. Eine Ankündigung oder ein Webhook, schon in der Warteschlange, kann noch einen Text von ihm
tragen. Ein Konto zu sperren ist etwas anderes: Sein Name bleibt, und seine Nachrichten auch.

Die Ereignisse fürs Protokoll: `ChatPruned`, `ChatExported`, `MemberForgotten` und `ConversationAbandoned`, die nicht
gesendet werden, und `ConversationArchived`, `ConversationUnarchived`, `ConversationDeleted` und `MessagesForgotten`,
die gesendet werden.

## Regeln, die jede Änderung einhält

- Jede Änderung ist eine Funktion, die der Handler einer Seite, ein MCP-Werkzeug und ein Konsolenbefehl gleichermaßen
  aufrufen. Sie läuft in einer Transaktion, die zuerst die Zeile der Unterhaltung sperrt, dann liest, prüft und
  schreibt; zwei Änderungen einer Unterhaltung warten aufeinander, und eine Ablehnung kommt, bevor etwas geschrieben
  ist. Auf SQLite, das keine Zeilensperren kennt, nimmt ein Schreiben, das nichts ändert, zuerst die Sperre der
  Datenbank.
- Eine Route liest die Mitgliedschaft zweimal, und zwar mit Absicht: einmal vor der Sperre, damit die Rechte geprüft
  sind, bevor die Eingabe gelesen wird, und einmal unter ihr, weil das Mitglied dazwischen gegangen sein kann. Ein
  Abfrageprotokoll zeigt das zweite Lesen als wiederholte Abfrage.
- Wer eine direkte Unterhaltung oder den Kanal eines Kontexts öffnet, die es vielleicht noch nicht gibt, sperrt zuerst
  die eine Zeile von `chat_locks`, dann die Unterhaltung, wenn es sie gibt: Öffnungen kommen nacheinander an die
  Reihe, und eine findet, was die vorige geöffnet hat. Eine Sperre auf einen Schlüssel, den es nicht gibt, sperrte
  auf MySQL und MariaDB eine Lücke des Index, und zwei Öffnungen benachbarter Schlüssel warteten dann aufeinander.
- Wer kein Mitglied ist, bekommt `404`; so bleibt verborgen, dass es die Unterhaltung gibt. Ein Mitglied, das etwas
  nicht darf, bekommt `Refused` (`403`): nur ein Besitzer ändert die Mitglieder, nur der Verfasser ändert oder löscht
  eine Nachricht. Eingaben, die nicht passen, ergeben einen Validierungsfehler (`422`) unter ihrem Feld. Beide
  Meldungen kommen in der aktuellen Sprache: Deutsch bringt das Paket in `lang/de.json` mit, und die eigene
  `lang/<locale>.json` einer Anwendung gewinnt, mit dem englischen Text als Schlüssel, für eine weitere Sprache oder
  eigenen Wortlaut.
- Jede Änderung meldet sich mit einem Ereignis, sobald die Transaktion bestätigt ist: `MessageSent`, `MessageEdited`,
  `MessageAppended`, `MessageDeleted`, `ReactionChanged`, `PinChanged`, `ReadUpTo` und `MembersChanged`. Sie werden
  auf dem eigenen Kanal `chat.members.person.{id}` jedes Mitglieds gesendet, das die Änderung nach ihrer Sperre liest;
  `ReadUpTo` nur auf dem des Lesenden, und `MembersChanged` zusätzlich auf den Kanälen derer, die gingen. Eine
  Unterhaltung hat keinen eigenen Kanal.

## Grenzen

- Eine Datenbank je Anwendung: Die Tabellen haben keine Spalte für einen Mandanten.
- Wer den Chat nicht mehr nutzen darf oder gesperrt wird, behält auf einer noch offenen Seite seinen eigenen Kanal,
  bis sie sich neu verbindet: Reverb kann ein Abonnement noch nicht vom Server aus beenden. Er
  hört nur, was in Unterhaltungen geschieht, deren Mitglied er noch ist; auch aus denen gehört er entfernt.
- Ein Webhook fragt, ob sein Mitglied noch Mitglied ist und ob es die Nachricht noch gibt, kurz vor dem Senden, nicht
  unter einer Sperre: Wer genau in diesem Moment geht, kann noch einmal davon hören.
- Die MCP-Werkzeuge `chat_direct_open` und `chat_channel_open` fragen die Anwendung (`ChatUser::may`,
  `ChatDirectory::reachable`, `ChatContext::may_open` und `ChatContext::members`) unter der Sperre, die alle Öffnungen
  teilen, damit MySQL und MariaDB sehen, was die Öffnung davor hinterließ: Öffnungen kommen nacheinander an die Reihe,
  und langsame Antworten verlangsamen jede Öffnung. Gemessen mit 50 gleichzeitigen Öffnungen verschiedener Kanäle
  wartete jede höchstens 0,9 bis 1,5 s (PostgreSQL, MySQL, MariaDB); mit 50 ms mehr in `may` 3,3 bis 4,1 s; mit 1,1 s
  mehr endet ein Aufruf nach 30 s mit `503`. Über die Routen fragt der Chat die Anwendung vor der Sperre, und eine
  Öffnung wartete höchstens 0,3 bis 0,6 s. Halte diese Antworten schnell.
- Lesebestätigungen je Person, Vorschaubilder, angenommene Anrufe und ein Status, der offline erscheint, kommen später.

## Entwickeln

- `cargo test --all-features --locked` gegen die Datenbank, die `DATABASE_URL` nennt: PostgreSQL, MySQL, MariaDB oder
  SQLite (`-- --test-threads=1`), jeder Test auf einer eigenen Kopie.
- Die Tests gleichzeitiger Änderungen, die zeigen, wie sehr sich 20 Sender in einem Kanal aufhalten, und die
  Messungen einer Unterhaltung mit 10 000 Nachrichten und einer Suche unter 20 000, samt den Plänen der Datenbank,
  leeren ihre Datenbank: Die Suite lässt
  sie aus, und sie laufen nur, wenn `CHAT_CONCURRENCY` dieselbe Datenbank nennt wie `DATABASE_URL`. Die CI führt sie
  neben den Tests jeder Datenbank auf einer eigenen aus; `scripts/concurrency.sh` auf eigenen Datenbanken.
- `scripts/check-features.sh` prüft die Bibliothek und ihre Tests mit clippy in jeder Kombination der Features, wie
  der Job Features der CI.
- `scripts/rust-like-ci.sh` führt die Jobs Rust, Core alone, Features und die Datenbank-Jobs der CI in Docker aus,
  diese Tests eingeschlossen.

## Lizenz

MIT, siehe [LICENSE](LICENSE).
