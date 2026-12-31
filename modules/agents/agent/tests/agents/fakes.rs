//! Connection modules that answer as Link's do, reaching nothing.

/// A Telegram module, as `lnk-telegram` answers `describe` and `rule`,
/// and its `connect` refusing the bot agent main has.
pub const TELEGRAM: &str = r#"#!/bin/sh
case "$1" in
  describe) echo '{"protocol": 1, "title":"Telegram","secret_fields":["bot_token"],"bridged":true,"hosts":["api.telegram.org"]}' ;;
  rule) echo '{"field":"bot_token","root":"api_root","host":"api.telegram.org","paths":[{"prefix":"bot{secret}/","rest":"name"},{"prefix":"file/bot{secret}/","rest":"path"}],"refuse":["bot{secret}/setwebhook","bot{secret}/logout","bot{secret}/close"],"methods":["GET","POST"],"public":":"}' ;;
  connect)
    case "$*" in
      *'"id":"123456","agent":"main"'*) echo "Error: that bot is agent main's already" >&2 ;;
      *) echo "Error: no bot here" >&2 ;;
    esac
    exit 1 ;;
  *) exit 1 ;;
esac
"#;

/// A Slack module, as `lnk-slack describe` answers.
pub const SLACK: &str = r#"#!/bin/sh
[ "$1" = describe ] && { echo '{"protocol": 1, "title":"Slack","secret_fields":["bot_token","app_token"],"bridged":true}'; exit 0; }
exit 1
"#;
