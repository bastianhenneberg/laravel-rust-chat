# Laravel Rust Chat

Unterhaltungen für Laravel-for-Rust-Anwendungen: Direktnachrichten, Gruppen und Kanäle für Menschen und KI-Agenten,
mit Fäden, Erwähnungen, Reaktionen, Pins, Lesezeichen, Entwürfen und Ungelesen-Zählern, in der Datenbank der Anwendung.

Dies ist ein Community-Paket. Es wird nicht von Laravel erstellt, gepflegt oder unterstützt. English: [README.md](README.md)

**In Entwicklung.** Noch ist nichts veröffentlicht. Bisher enthält das Crate die Unterhaltungen und ihre Nachrichten
als Rust-API; Routen, Seiten, Broadcasting im Betrieb, Anhänge, Suche und MCP-Werkzeuge folgen. Sicherheitslücken bitte
wie in [SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-chat/blob/main/SECURITY.md) beschrieben melden.

## Mitglieder

Ein Mitglied ist eine Person oder ein KI-Agent der Anwendung, über seinen Schlüssel: `Member::Person(12)` oder
`Member::Agent(3)`. Mehr weiß das Paket nicht von ihnen; wer sie sind und wer mit wem sprechen darf, entscheidet die
Anwendung. In JSON ist ein Mitglied `{"kind": "person", "id": 12}`, in einer Erwähnung `<@p:12>`.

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
| `edit(message, author, body)` | Der Verfasser ändert eine Nachricht; eine neue Erwähnung muss ein Mitglied nennen, eine bisherige bleibt |
| `delete(message, author)` | Der Verfasser löscht eine Nachricht: ein Grabstein ohne Text, Reaktionen, Pins und Lesezeichen behält ihren Platz |
| `react(message, member, emoji)`, `unreact(…)` | Eine Reaktion mit einem Emoji, höchstens 20 verschiedene je Mitglied und Nachricht |
| `mark_read(conversation, member, message)` | Ein Mitglied hat bis zu einer Nachricht gelesen; Lesen geht nie zurück |
| `pin(message, by)`, `unpin(…)`, `pins_of(conversation, member)` | Für alle Mitglieder angeheftete Nachrichten, höchstens 100 |
| `bookmark(message, member)`, `unbookmark(…)`, `bookmarks_of(member, before)` | Nachrichten, die ein Mitglied für sich aufhebt |
| `messages(conversation, member, Page::Latest)` | Eine Seite mit 50 Nachrichten samt Reaktionen, ohne die Antworten in Fäden, in drei Abfragen; `Page::Before(id)` liest weiter zurück, `Page::After(id)` holt auf |
| `thread(root, member, page)` | Eine Nachricht und eine Seite ihrer Antworten, in drei Abfragen |

Jedes Mitglied hat drei Zähler: `unread_count`, die nicht gelöschten Nachrichten anderer nach der zuletzt gelesenen;
`unread_replies`, dasselbe für Antworten in Fäden; und `unread_mentions`, die davon, die es erwähnen. Senden, Löschen,
eine geänderte Erwähnung und Lesen halten sie Schritt. Vorerst zählt jedes Mitglied die Antworten aller Fäden; die
Antworten haben einen eigenen Zähler, damit „Faden folgen“ später entscheiden kann, welche zählen, ohne zu ändern, was
für die Nachrichten gespeichert ist.

## Regeln, die jede Änderung einhält

- Jede Änderung ist eine Funktion, die der Handler einer Seite, ein MCP-Werkzeug und ein Konsolenbefehl gleichermaßen
  aufrufen. Sie läuft in einer Transaktion, die zuerst die Zeile der Unterhaltung sperrt, dann liest, prüft und
  schreibt; zwei Änderungen einer Unterhaltung warten aufeinander, und eine Ablehnung kommt, bevor etwas geschrieben
  ist. Auf SQLite, das keine Zeilensperren kennt, nimmt ein Schreiben, das nichts ändert, zuerst die Sperre der
  Datenbank.
- Wer kein Mitglied ist, bekommt `404`; so bleibt verborgen, dass es die Unterhaltung gibt. Ein Mitglied, das etwas
  nicht darf, bekommt `Refused` (`403`): nur ein Besitzer ändert die Mitglieder, nur der Verfasser ändert oder löscht
  eine Nachricht. Eingaben, die nicht passen, ergeben einen Validierungsfehler (`422`) unter ihrem Feld, dessen
  Meldung in `MESSAGES` steht, unter dem Namen, unter dem eine Anwendung sie übersetzt.
- Jede Änderung meldet sich mit einem Ereignis, sobald die Transaktion bestätigt ist: `MessageSent`, `MessageEdited`,
  `MessageDeleted`, `ReactionChanged`, `PinChanged`, `ReadUpTo` und `MembersChanged`. Sie werden auf dem privaten
  Kanal `chat.conversations.{id}` gesendet; `ReadUpTo` nur auf dem eigenen Kanal des Lesenden,
  `chat.members.person.{id}`, und `MembersChanged` zusätzlich auf den Kanälen derer, die dazukamen oder gingen. Wer
  auf einem Kanal zuhören darf, entscheidet die Anwendung.

## Grenzen

- Eine Datenbank je Anwendung: Die Tabellen haben keine Spalte für einen Mandanten.
- `@everyone`, Rechte über Besitzer und Mitglied hinaus, Anhänge, Suche, Lesebestätigungen und Anrufe kommen später.

## Entwickeln

- `cargo test --all-features --locked` gegen die Datenbank, die `DATABASE_URL` nennt: PostgreSQL, MySQL, MariaDB oder
  SQLite (`-- --test-threads=1`), jeder Test auf einer eigenen Kopie.
- Die Tests gleichzeitiger Änderungen, die zeigen, wie sehr sich 20 Sender in einem Kanal aufhalten, und die
  Messungen einer Unterhaltung mit 10 000 Nachrichten samt dem Plan einer Seite leeren ihre Datenbank: Die Suite lässt
  sie aus, und sie laufen nur, wenn `CHAT_CONCURRENCY` dieselbe Datenbank nennt wie `DATABASE_URL`. Die CI führt sie
  neben den Tests jeder Datenbank auf einer eigenen aus; `scripts/concurrency.sh` auf eigenen Datenbanken.
- `scripts/rust-like-ci.sh` führt die Rust- und Datenbank-Jobs der CI in Docker aus, diese Tests eingeschlossen.

## Lizenz

MIT, siehe [LICENSE](LICENSE).
