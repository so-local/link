//! Anthropic's betas on their way to it, with the one its OAuth tokens need.

use super::prepare;
use super::tests::{key, sent, wired};
use link_model_contract::route::ModelKey;

/// An OAuth token goes on with its beta, in one list with each the program
/// asks for, whether or not it asks for that; an API key with those alone.
#[test]
fn an_oauth_token_goes_on_with_its_beta() {
    for (real, asked, betas) in [
        ("sk-ant-oat01-real", "", "oauth-2025-04-20"),
        (
            "sk-ant-oat01-real",
            "anthropic-beta: a-1, b-2\r\nAnthropic-Beta: c-3\r\n",
            "a-1,b-2,c-3,oauth-2025-04-20",
        ),
        (
            "sk-ant-oat01-real",
            "anthropic-beta: oauth-2025-04-20,a-1\r\n",
            "oauth-2025-04-20,a-1",
        ),
        ("sk-ant-api03-real", "anthropic-beta: a-1\r\n", "a-1"),
        ("sk-ant-api03-real", "", ""),
    ] {
        let key = ModelKey {
            key: real.to_string().into(),
            ..key("anthropic")
        };
        let head =
            format!("POST /_link/model/v1/messages HTTP/1.1\r\n{asked}Content-Length: 2\r\n\r\n");
        let sent = sent(&prepare(&key, &wired(head.as_bytes()), b"{}", false).unwrap());
        let lines = sent.lines().filter_map(|line| line.split_once(": "));
        let found: Vec<&str> = lines
            .filter(|(name, _)| name.eq_ignore_ascii_case("anthropic-beta"))
            .map(|(_, value)| value)
            .collect();
        let wanted: Vec<&str> = Some(betas).filter(|b| !b.is_empty()).into_iter().collect();
        assert_eq!(found, wanted, "{real} {asked}: {sent}");
    }
}
