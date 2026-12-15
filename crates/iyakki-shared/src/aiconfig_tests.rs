use super::*;

#[test]
fn parse_empty_string() {
    let config = AiConfig::parse("").unwrap();
    assert_eq!(config.chat_url, None);
    assert_eq!(config.chat_model, "default");
    assert_eq!(config.chat_key_file, None);
    assert_eq!(config.chat_key_env, None);
    assert_eq!(config.rag_docs, "/var/lib/iyakki/docs");
    assert_eq!(config.mcp_config, "/etc/iyakki/mcp.json");
}

#[test]
fn parse_valid_chat_url() {
    let config = AiConfig::parse("chat.url = https://api.openai.com/v1/chat/completions").unwrap();
    assert_eq!(config.chat_url, Some("https://api.openai.com/v1/chat/completions".into()));
}

#[test]
fn parse_valid_chat_model() {
    let config = AiConfig::parse("chat.model = gpt-4o").unwrap();
    assert_eq!(config.chat_model, "gpt-4o");
}

#[test]
fn parse_valid_chat_key_file() {
    let config = AiConfig::parse("chat.key_file = /etc/iyakki/key").unwrap();
    assert_eq!(config.chat_key_file, Some("/etc/iyakki/key".into()));
}

#[test]
fn parse_valid_chat_key_env() {
    let config = AiConfig::parse("chat.key_env = OPENAI_API_KEY").unwrap();
    assert_eq!(config.chat_key_env, Some("OPENAI_API_KEY".into()));
}

#[test]
fn parse_valid_rag_docs() {
    let config = AiConfig::parse("rag.docs = /var/lib/iyakki/documents").unwrap();
    assert_eq!(config.rag_docs, "/var/lib/iyakki/documents");
}

#[test]
fn parse_valid_mcp_config() {
    let config = AiConfig::parse("mcp.config = /etc/iyakki/mcp.conf").unwrap();
    assert_eq!(config.mcp_config, "/etc/iyakki/mcp.conf");
}

#[test]
fn parse_multiple_keys() {
    let config = AiConfig::parse(
        "chat.url = https://api.openai.com/v1/chat/completions\nchat.model = gpt-4o-mini\nrag.docs = /var/lib/iyakki/docs",
    ).unwrap();
    assert_eq!(config.chat_url, Some("https://api.openai.com/v1/chat/completions".into()));
    assert_eq!(config.chat_model, "gpt-4o-mini");
    assert_eq!(config.rag_docs, "/var/lib/iyakki/docs");
}

#[test]
fn parse_invalid_url() {
    let err = AiConfig::parse("chat.url = not-a-url").unwrap_err();
    assert_eq!(err, ConfigError::BadUrl);
}

#[test]
fn parse_syntax_error() {
    let err = AiConfig::parse("chat.url").unwrap_err();
    assert_eq!(err, ConfigError::Syntax(1));
}

#[test]
fn parse_unknown_key() {
    let err = AiConfig::parse("unknown.key = value").unwrap_err();
    assert_eq!(err, ConfigError::UnknownKey("unknown.key".into()));
}

#[test]
fn parse_comment_line() {
    let config = AiConfig::parse("# this is a comment\nchat.model = gpt-4o-mini").unwrap();
    assert_eq!(config.chat_model, "gpt-4o-mini");
}

#[test]
fn parse_whitespace_around_key_value() {
    let config = AiConfig::parse("  chat.model  =  gpt-4o-mini  ").unwrap();
    assert_eq!(config.chat_model, "gpt-4o-mini");
}

#[test]
fn load_nonexistent_file_returns_defaults() {
    let config = AiConfig::load("/nonexistent/file");
    assert_eq!(config.chat_model, "default");
    assert_eq!(config.rag_docs, "/var/lib/iyakki/docs");
    assert_eq!(config.mcp_config, "/etc/iyakki/mcp.json");
}
