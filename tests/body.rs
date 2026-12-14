//! A message's text: `CommonMark` without HTML. Whatever could run in a browser is refused or turned into text before
//! a page ever renders it.

use laravel_rust_chat::{
    BODY_EMPTY, Block, Body, Document, Inline, LINK_SCHEME, MAX_BODY_CHARS, MAX_MENTIONS, MAX_NESTING, Member,
    ParseError, TEXT_TURNED_AROUND,
};

fn document(text: &str) -> Document {
    Body::parse(text).unwrap().document()
}

fn texts(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|inline| match inline {
            Inline::Text { text } | Inline::Code { text } => text.clone(),
            Inline::Emphasis { content } | Inline::Strong { content } | Inline::Strikethrough { content } => {
                texts(content)
            }
            Inline::Link { content, .. } => texts(content),
            Inline::Mention { member } => member.to_string(),
            Inline::LineBreak => "\n".to_owned(),
            _ => String::new(),
        })
        .collect()
}

#[test]
fn a_script_tag_stays_text() {
    let read = document("Hi <script>alert(1)</script> there");

    let [Block::Paragraph { content }] = read.blocks.as_slice() else {
        panic!("{read:?}");
    };
    assert!(content.iter().all(|inline| !matches!(inline, Inline::Link { .. })));
    assert_eq!(texts(content), "Hi <script>alert(1)</script> there");
}

#[test]
fn an_html_block_is_shown_as_code() {
    let read = document("<div onclick=\"steal()\">\n<img src=x onerror=alert(1)>\n</div>");

    let [Block::Code { language, text }] = read.blocks.as_slice() else {
        panic!("{read:?}");
    };
    assert_eq!(language, &None);
    assert!(text.contains("onerror=alert(1)"), "{text}");
}

#[test]
fn only_web_and_mail_links_are_taken() {
    for text in [
        "[click](javascript:alert(1))",
        "[click](JaVaScRiPt:alert(1))",
        "[click](data:text/html;base64,PHNjcmlwdD4=)",
        "[click](vbscript:msgbox)",
        "<javascript:alert(1)>",
        "[click](//evil.example)",
        "[click](/relative)",
        "[click](https://)",
        "![x](javascript:alert(1))",
    ] {
        let refused = Body::parse(text).unwrap_err();
        assert_eq!(refused, ParseError::LinkScheme, "{text}");
        assert_eq!(refused.message(), LINK_SCHEME);
    }
    let links: Vec<String> = [
        "[site](https://example.com/a?b=c)",
        "<https://example.com>",
        "<ada@example.com>",
    ]
    .iter()
    .map(|text| match document(text).blocks.as_slice() {
        [Block::Paragraph { content }] => match content.as_slice() {
            [Inline::Link { href, .. }] => href.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    })
    .collect();
    assert_eq!(
        links,
        [
            "https://example.com/a?b=c",
            "https://example.com",
            "mailto:ada@example.com"
        ]
    );
}

#[test]
fn an_image_becomes_a_link_to_it() {
    let read = document("![a cat](https://example.com/cat.png)");

    let [Block::Paragraph { content }] = read.blocks.as_slice() else {
        panic!("{read:?}");
    };
    let [Inline::Link { href, content }] = content.as_slice() else {
        panic!("{content:?}");
    };
    assert_eq!(
        (href.as_str(), texts(content).as_str()),
        ("https://example.com/cat.png", "a cat")
    );
}

#[test]
fn mentions_are_read_from_the_text_but_not_from_code() {
    let body = Body::parse("Hi <@p:2> and <@a:7>, `<@p:3>` stays code, <@p:2> again").unwrap();

    assert_eq!(body.mentions(), [Member::Person(2), Member::Agent(7)]);
    let escaped = Body::parse("\\<@p:2> and &lt;@p:3&gt;").unwrap();
    assert_eq!(escaped.mentions(), [Member::Person(2), Member::Person(3)]);
    let too_many = (1..=MAX_MENTIONS + 1)
        .map(|id| format!("<@p:{id}>"))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(Body::parse(&too_many).unwrap_err(), ParseError::TooManyMentions);
}

#[test]
fn a_body_has_text_within_its_length() {
    assert_eq!(Body::parse(" \n\n ").unwrap_err(), ParseError::BodyEmpty);
    assert_eq!(ParseError::BodyEmpty.message(), BODY_EMPTY);
    Body::parse(&"ä".repeat(MAX_BODY_CHARS)).unwrap();
    assert_eq!(
        Body::parse(&"a".repeat(MAX_BODY_CHARS + 1)).unwrap_err(),
        ParseError::BodyTooLong
    );
    assert_eq!(Body::parse("a\u{0}b").unwrap_err(), ParseError::BodyControlCharacter);
    for invisible in ["\u{200B}", "\u{FEFF}\n\u{3164}", "\u{2800}"] {
        assert_eq!(
            Body::parse(invisible).unwrap_err(),
            ParseError::BodyEmpty,
            "{invisible:?}"
        );
    }
    assert_eq!(Body::parse("\n\nHi\r\nthere  \n").unwrap().as_str(), "Hi\nthere");
}

#[test]
fn deep_nesting_is_refused_without_overflowing_the_stack() {
    Body::parse(&format!("{} a", ">".repeat(MAX_NESTING - 1))).unwrap();
    assert_eq!(
        Body::parse(&format!("{} a", ">".repeat(MAX_NESTING))).unwrap_err(),
        ParseError::NestedTooDeeply
    );
    let emphasis = format!("{}a{}", "*".repeat(3900), "*".repeat(3900));
    assert_eq!(Body::parse(&emphasis).unwrap_err(), ParseError::NestedTooDeeply);
    assert_eq!(
        Body::parse(&format!("{}a", "1. ".repeat(2000))).unwrap_err(),
        ParseError::NestedTooDeeply
    );
}

#[test]
fn the_text_of_a_body_is_kept_out_of_logs() {
    let body = Body::parse("My password is `hunter2`, see [here](mailto:ada@example.com)").unwrap();

    assert_eq!(format!("{body:?}"), "Body(\"M…\")");
    let document = format!("{:?}", body.document());
    for secret in ["password", "hunter2", "ada@example.com", "here"] {
        assert!(!document.contains(secret), "{document}");
    }
}

#[test]
fn a_body_is_read_through_its_checks() {
    let refused = serde_json::from_str::<Body>("\"[x](javascript:alert(1))\"").unwrap_err();

    assert!(refused.to_string().contains(LINK_SCHEME), "{refused}");
    assert_eq!(
        serde_json::to_string(&Body::parse("**Hi**").unwrap()).unwrap(),
        "\"**Hi**\""
    );
}

#[test]
fn text_that_would_turn_around_what_follows_is_refused() {
    for text in [
        "invoice\u{202E}fdp.exe",
        "[pay here](https://evil.example\u{202E}moc.knab)",
        "a\u{2067}b\u{2069}",
    ] {
        let refused = Body::parse(text).unwrap_err();
        assert_eq!(refused, ParseError::TurnedAround, "{text:?}");
        assert_eq!(refused.message(), TEXT_TURNED_AROUND);
    }
    for text in ["שלום\u{200F} Ada", "مرحبا\u{200E} ok", "👩\u{200D}💻 ready"] {
        Body::parse(text).unwrap();
    }
}
