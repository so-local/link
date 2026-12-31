/// A one-time code for the owner to send the bot: 8 letters and digits,
/// which a Telegram `/start` link can carry.
pub fn pairing_code() -> anyhow::Result<String> {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let random = link_files::random_token()?;
    let bytes = random.as_bytes().chunks(2).take(8).map(|pair| {
        let byte = u8::from_str_radix(std::str::from_utf8(pair).unwrap_or("0"), 16).unwrap_or(0);
        ALPHABET[usize::from(byte) % ALPHABET.len()] as char
    });
    Ok(bytes.collect())
}

/// A pairing code nobody sent the bot in its time:
/// `failed` says it expired, and names the command that makes a new one.
#[derive(Debug)]
pub struct Expired {
    /// The connection the code was for, as `lnk agent connect` names it.
    pub connection: String,
    /// How long the code waited.
    pub waited: std::time::Duration,
}

impl std::fmt::Display for Expired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the code didn't reach the bot in {} minutes",
            self.waited.as_secs() / 60
        )
    }
}

impl std::error::Error for Expired {}

/// The steps a person takes on a connection's own pages, from code that
/// holds no `Out`: one paragraph each.
pub fn steps_aside(steps: &[String]) {
    for step in steps {
        link_format::aside(link_format::Text(link_format::Prose::from(
            link_format::Sentence::adopt(step.trim()),
        )));
    }
}

/// A line in the log of a program that holds no `Out` (a bridge's
/// `bridge.log`): what happened along the way.
pub fn note(text: &str) {
    link_format::aside(link_format::Note(link_format::Sentence::adopt(text)));
}

/// A warning in that log: something went wrong and it goes on.
pub fn warn(text: &str) {
    link_format::aside(link_format::Report::warning(link_format::Sentence::adopt(
        text,
    )));
}

/// What a bridge posts in a chat when its agent couldn't answer: what its
/// endpoint's refusal says the person is told ([`crate::Refused`]), that
/// the agent can't answer now where its model was refused
/// ([`crate::acp::Failed`]), else what the bridge says
/// ([`crate::Unanswered`]): that its log on its computer says why, or the
/// words of whoever runs it where the person can't read that log. Never
/// why, which holds the endpoint's address or the harness's own error
/// text, and may be read by everyone in a group. Why goes to the bridge's
/// log (stderr, `bridge.log`), here.
pub fn couldnt_answer(bridge: &crate::Bridge, err: &anyhow::Error) -> String {
    unanswered(bridge, err, |refusal| {
        refusal.others(std::time::SystemTime::now())
    })
}

/// [`couldnt_answer`] in the owner's own chat, which hears why its model
/// was refused and what to do, in Link's words.
pub fn couldnt_answer_owner(bridge: &crate::Bridge, err: &anyhow::Error) -> String {
    unanswered(bridge, err, owners_words)
}

/// What a chat is shown when `err` ended its turn after its model had
/// answered: the answer, then what `told` says of `err`. Any other `err` is
/// given back, for its chat to be told alone.
pub fn answered_first(
    err: anyhow::Error,
    told: impl FnOnce(&anyhow::Error) -> String,
) -> anyhow::Result<String> {
    let answer = err
        .chain()
        .find_map(|cause| cause.downcast_ref::<crate::acp::Answered>())
        .and_then(|answered| answered.answer.as_deref());
    match answer {
        Some(answer) => Ok(format!("{}\n\n{}", answer.trim_end(), told(&err))),
        None => Err(err),
    }
}

fn unanswered(
    bridge: &crate::Bridge,
    err: &anyhow::Error,
    refused: impl FnOnce(&link_model_contract::chat::refusal::Refusal) -> String,
) -> String {
    warn(&format!("{}: {err:#}", bridge.agent));
    if let Some(failed) = failed(err) {
        let why = link_format::clean(&failed.why);
        warn(&format!("{}: its harness said: {why}", bridge.agent));
    }
    words(bridge, err, refused)
}

/// [`couldnt_answer`]'s words, nothing logged, or [`couldnt_answer_owner`]'s
/// in the `owners` own chat.
pub(super) fn why_unanswered(bridge: &crate::Bridge, err: &anyhow::Error, owners: bool) -> String {
    words(bridge, err, |refusal| match owners {
        true => owners_words(refusal),
        false => refusal.others(std::time::SystemTime::now()),
    })
}

fn owners_words(refusal: &link_model_contract::chat::refusal::Refusal) -> String {
    let why = refusal.owner("its provider's", std::time::SystemTime::now());
    format!("Your agent couldn't answer: {why}.")
}

fn failed(err: &anyhow::Error) -> Option<&crate::acp::Failed> {
    err.chain()
        .find_map(|cause| cause.downcast_ref::<crate::acp::Answered>())
        .and_then(|answered| answered.failed.as_deref())
}

fn words(
    bridge: &crate::Bridge,
    err: &anyhow::Error,
    refused: impl FnOnce(&link_model_contract::chat::refusal::Refusal) -> String,
) -> String {
    if let Some(failed) = failed(err) {
        return refused(&failed.refusal);
    }
    let told = err
        .chain()
        .find_map(|cause| cause.downcast_ref::<crate::Refused>())
        .and_then(|refused| refused.told.clone());
    match (told, &bridge.unanswered) {
        (Some(told), _) => told,
        (None, crate::Unanswered::Told { text }) => link_format::clean(text),
        (None, crate::Unanswered::Log) => format!(
            "Your agent couldn't answer. Its log on its computer says why: \
             ~/.lnk/data/agents/{}/logs/bridge.log",
            link_format::clean(&bridge.agent)
        ),
    }
}

/// Whether a message's `text` is the pairing `code`, alone (any case,
/// spaces around it) or after Telegram's `/start`, as its link sends it.
/// Never a message that merely holds it: a long one would try thousands
/// of codes at once.
pub fn is_code(text: &str, code: &str) -> bool {
    let text = text.trim();
    let text = match text.split_once(char::is_whitespace) {
        Some((start, rest)) if start.eq_ignore_ascii_case("/start") => rest.trim(),
        _ => text,
    };
    !code.is_empty() && text.eq_ignore_ascii_case(code)
}

/// `text` itself, then `text` without each matching wrapper of `wrappers`
/// around it: the styling a platform keeps around a pasted code (`*`,
/// `` ` ``).
pub fn unwrapped<'a>(text: &'a str, wrappers: &'a [String]) -> impl Iterator<Item = &'a str> {
    let text = text.trim();
    std::iter::once(text).chain(wrappers.iter().filter_map(move |wrapper| {
        text.strip_prefix(wrapper.as_str())
            .and_then(|inner| inner.strip_suffix(wrapper.as_str()))
    }))
}

/// The code `text` is, alone, plain or inside one matching wrapper of
/// `wrappers`, where it reads as one a cloud makes
/// ([`crate::constants::CLOUD_CODE`]): how a bot that pairs on a cloud
/// reads a code it doesn't know. A greeting, a sentence or a long message
/// holding a code is none.
pub fn looks_like_code(text: &str, wrappers: &[String]) -> Option<String> {
    unwrapped(text, wrappers)
        .map(str::trim)
        .find(|inner| {
            crate::constants::CLOUD_CODE.contains(&inner.len())
                && inner.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .map(str::to_string)
}

/// Whether `text` holds `code` as a word of its own, in any case (its
/// alphabet has no two letters alike but for case), compared in constant
/// time: a mention with the code (`@company 4K7P2QXM`). A word is letters
/// and digits of any script, and `_`, so `éAB23CD45` or `AB23CD45_x`
/// holds no code.
pub fn has_code(text: &str, code: &link_secretive::Secret) -> bool {
    let code = code.expose().to_ascii_uppercase();
    !code.is_empty()
        && text
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .fold(false, |found, word| {
                link_secretive::equal(word.to_ascii_uppercase().as_bytes(), code.as_bytes()) | found
            })
}

/// `number` as the harnesses take a phone number (Signal's): `+` and 8 to 15 digits
/// (`+15551234567`). Spaces, dashes, dots and brackets are dropped, and a
/// leading `00` is read as `+`.
pub fn normalize_number(number: &str) -> Option<String> {
    let kept: String = number
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '.' | '(' | ')'))
        .collect();
    let digits = kept
        .strip_prefix('+')
        .or_else(|| kept.strip_prefix("00"))
        .unwrap_or(&kept);
    let valid = (8..=15).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
        && !digits.starts_with('0');
    valid.then(|| format!("+{digits}"))
}

/// Whether `number` is one [`normalize_number`] gives: `+` and digits.
pub fn is_number(number: &str) -> bool {
    normalize_number(number).as_deref() == Some(number)
}

/// `text` as a QR code for a terminal, two rows of modules per line: how
/// a linked connection shows the link to scan.
pub fn qr(text: &str) -> anyhow::Result<String> {
    let code = qrcode::QrCode::new(text.as_bytes())
        .map_err(|err| anyhow::anyhow!("making the QR code: {err}"))?;
    Ok(code
        .render::<qrcode::render::unicode::Dense1x2>()
        .dark_color(qrcode::render::unicode::Dense1x2::Light)
        .light_color(qrcode::render::unicode::Dense1x2::Dark)
        .quiet_zone(true)
        .build())
}

/// Opens `url` in a browser, unless `LNK_NO_BROWSER` is set.
pub fn open(url: &str) {
    if std::env::var_os("LNK_NO_BROWSER").is_some() {
        return;
    }
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = link_secretive::process::command(opener)
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A share's code is a word of a message, whole, and never empty.
    #[test]
    fn a_shares_code_is_a_word_of_the_message() {
        let code = link_secretive::Secret::from("AB23CD45".to_string());
        for yes in [
            "<@U0BOT> AB23CD45",
            "AB23CD45",
            "@company AB23CD45!",
            "x\nAB23CD45\n",
            // In any case, as a phone's keyboard may write it.
            "ab23cd45",
            "<@U0BOT> Ab23Cd45.",
            "«AB23CD45»",
        ] {
            assert!(has_code(yes, &code), "{yes}");
        }
        for no in [
            "AB23CD4",
            "AB23CD456",
            "<@U0BOT>",
            "",
            "XAB23CD45",
            // A letter of any script, or `_`, makes it another word.
            "éAB23CD45",
            "AB23CD45é",
            "AB23CD45_x",
            "_AB23CD45",
        ] {
            assert!(!has_code(no, &code), "{no}");
        }
        assert!(!has_code(
            "anything",
            &link_secretive::Secret::from(String::new())
        ));
    }

    #[test]
    fn phone_numbers() {
        for (typed, number) in [
            ("+1 555 123 4567", "+15551234567"),
            ("0044 (20) 7946-0958", "+442079460958"),
            ("15551234567", "+15551234567"),
            ("+31.6.12345678", "+31612345678"),
        ] {
            assert_eq!(normalize_number(typed).as_deref(), Some(number), "{typed}");
        }
        for bad in [
            "",
            "+",
            "12345",
            "+0123456789",
            "+1555abc4567",
            "+1234567890123456",
        ] {
            assert_eq!(normalize_number(bad), None, "{bad}");
        }
        assert!(is_number("+15551234567"));
        assert!(!is_number("15551234567"));
        assert!(!is_number("+1 555"));
        assert!(!is_number("+15551234567; rm -rf ~"));
    }

    #[test]
    fn a_failure_is_told_without_its_details() {
        let err = anyhow::anyhow!("reaching the agent: http://127.0.0.1:18800/v1/chat/completions");
        let bridge = crate::Bridge {
            agent: "main".into(),
            ..Default::default()
        };
        let said = couldnt_answer(&bridge, &err);
        assert!(
            !said.contains("127.0.0.1") && !said.contains("18800"),
            "{said}"
        );
        assert!(said.contains("agents/main/logs/bridge.log"), "{said}");
    }

    /// An endpoint on a port of its own that refuses to open the
    /// harness's ACP with `status` and `body`, once it's read each
    /// request whole, as what relays to a harness does when it can't
    /// reach it.
    async fn refusing(status: &'static str, body: serde_json::Value) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = body.to_string();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    match stream.read(&mut byte).await {
                        Ok(1) => head.push(byte[0]),
                        _ => break,
                    }
                }
                let answer = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    /// What stands between the bridge and the harness refused to reach
    /// it and said what the person is told: they're told that, whose
    /// fault it is and what to do, never a log on a computer they can't
    /// open. Why goes to the bridge's log.
    #[tokio::test]
    async fn an_endpoints_refusal_is_told_as_it_says() {
        let told = "The relay couldn't hand your message to your agent. Try again in a minute.";
        let endpoint = refusing(
            "503 Service Unavailable",
            serde_json::json!({"error": {
                "message": "reaching the agent's machine: refused",
                "told": told,
            }}),
        )
        .await;
        let bridge = crate::Bridge {
            agent: "k3m4n5p6q7r8".into(),
            endpoint,
            ..Default::default()
        };
        let (progress, _) = tokio::sync::watch::channel(crate::Progress::default());
        let err = crate::ask(&bridge, "telegram:42", "hello", &progress)
            .await
            .unwrap_err();
        let said = couldnt_answer(&bridge, &err);
        assert_eq!(said, told);
    }

    /// A refusal that says nothing for the person: a bridge on their own
    /// machine points at its log there, and one run where they can't read
    /// its log says its runner's words, never a path.
    #[tokio::test]
    async fn a_refusal_without_words_is_told_as_the_bridge_says() {
        let endpoint = refusing(
            "502 Bad Gateway",
            serde_json::json!({"error": {"message": "the harness is starting"}}),
        )
        .await;
        let here = crate::Bridge {
            agent: "k3m4n5p6q7r8".into(),
            endpoint,
            ..Default::default()
        };
        let (progress, _) = tokio::sync::watch::channel(crate::Progress::default());
        let err = crate::ask(&here, "telegram:42", "hello", &progress)
            .await
            .unwrap_err();
        let refused = err.downcast_ref::<crate::Refused>().unwrap();
        assert_eq!(
            (refused.status, refused.message.as_str()),
            (502, "the harness is starting")
        );
        assert!(
            couldnt_answer(&here, &err).ends_with("agents/k3m4n5p6q7r8/logs/bridge.log"),
            "{}",
            couldnt_answer(&here, &err)
        );
        let words = "Your agent couldn't answer, through no fault of yours. Try again in a minute.";
        let elsewhere = crate::Bridge {
            unanswered: crate::Unanswered::Told { text: words.into() },
            endpoint: here.endpoint.clone(),
            ..Default::default()
        };
        assert_eq!(couldnt_answer(&elsewhere, &err), words);
        // Any failure, refused or not.
        assert_eq!(
            couldnt_answer(&elsewhere, &anyhow::anyhow!("the agent answered: 401")),
            words
        );
    }

    /// The runner's words cross to the module on its line, and a bridge
    /// that leaves them out points at its log.
    #[test]
    fn what_a_bridge_tells_is_on_its_line() {
        let told = crate::Bridge {
            unanswered: crate::Unanswered::Told { text: "x".into() },
            ..Default::default()
        };
        let line = serde_json::to_value(&told).unwrap();
        assert_eq!(
            line["unanswered"],
            serde_json::json!({"kind": "told", "text": "x"})
        );
        let back: crate::Bridge = serde_json::from_value(line).unwrap();
        assert_eq!(back.unanswered, told.unanswered);
        let plain = serde_json::to_value(crate::Bridge::default()).unwrap();
        assert!(plain.get("unanswered").is_none(), "{plain}");
    }

    #[test]
    fn a_code_is_the_whole_message() {
        assert!(is_code("K7QM2XPA", "K7QM2XPA"));
        assert!(is_code(" k7qm2xpa\n", "K7QM2XPA"));
        assert!(is_code("/start K7QM2XPA", "K7QM2XPA"));
        // Every code a long message holds is never tried.
        assert!(!is_code("AAAAK7QM2XPAAAAA", "K7QM2XPA"));
        assert!(!is_code("my code is K7QM2XPA", "K7QM2XPA"));
        assert!(!is_code("/start", "K7QM2XPA"));
        assert!(!is_code("", ""));
    }

    /// A code a cloud makes is read alone, plain or in one wrapper, and
    /// never out of a sentence, a greeting or one too short.
    #[test]
    fn a_cloud_code_is_read_alone() {
        let wrappers = vec!["`".to_string(), "**".to_string()];
        let code = "abcdefghijklmnopqrstuvwxyz";
        for yes in [
            code.to_string(),
            format!(" `{code}` "),
            format!("**{code}**"),
        ] {
            assert_eq!(
                looks_like_code(&yes, &wrappers).as_deref(),
                Some(code),
                "{yes}"
            );
        }
        let sentence = format!("my code is {code}");
        let unmatched = format!("*{code}*");
        for no in ["hi", "hello there", "short1", &sentence, &unmatched] {
            assert_eq!(looks_like_code(no, &wrappers), None, "{no}");
        }
    }

    #[test]
    fn pairing_codes() {
        let code = pairing_code().unwrap();
        assert_eq!(code.len(), 8);
        assert!(
            code.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        );
        assert_ne!(code, pairing_code().unwrap());
    }
}
