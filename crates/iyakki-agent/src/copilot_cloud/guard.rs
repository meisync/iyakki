//! What may leave the computer in a task for the cloud agent (F-SDK-5950): no secret, nothing private. The private scan is the Rust twin of
//! `dist/release/personal-scan.sh` (the public export's check): the person's own denylist file (one fixed string per line, kept outside the repository),
//! the account's home path, other people's home paths and e-mail addresses other than a noreply one. A hit is never printed.

use std::path::Path;
use std::sync::Arc;

/// (prefix, the fewest characters that must follow it)
const TOKEN_PREFIXES: [(&str, usize); 9] = [("ghp_", 20), ("gho_", 20), ("ghu_", 20), ("ghs_", 20), ("ghr_", 20), ("github_pat_", 20), ("sk-ant-", 20), ("AKIA", 16), ("xox", 10)];

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Does the text hold a vault value, the GitHub token itself, a token-looking string or a private key block?
pub fn secret_in(text: &str, secrets: &[String], token: &str) -> bool {
    if (!token.is_empty() && text.contains(token)) || secrets.iter().any(|s| s.trim().len() >= 6 && text.contains(s.trim())) {
        return true;
    }
    if text.contains("PRIVATE KEY-----") && text.contains("-----BEGIN") {
        return true;
    }
    TOKEN_PREFIXES.iter().any(|(p, n)| text.match_indices(p).any(|(i, _)| text[i + p.len()..].chars().take_while(|c| token_char(*c)).count() >= *n))
}

fn emails_other_than_noreply(text: &str) -> bool {
    text.match_indices('@').any(|(i, _)| {
        let local: String = text[..i].chars().rev().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-')).collect::<Vec<_>>().into_iter().rev().collect();
        let domain: String = text[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
        !local.is_empty() && domain.trim_end_matches('.').contains('.') && !local.eq_ignore_ascii_case("noreply")
    })
}

fn foreign_home_path(text: &str) -> bool {
    const GENERIC: [&str; 5] = ["admin", "iyakki", "user", "username", "name"];
    text.match_indices("/home/").any(|(i, _)| {
        let name: String = text[i + 6..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')).collect();
        !name.is_empty() && !GENERIC.contains(&name.as_str()) && !name.starts_with('<')
    })
}

/// The scan as a closure: `deny` is the person's denylist file (missing: only the generic checks run, as in the script), `home` the account's home folder.
pub fn private_scan_from_files(deny: Option<&Path>, home: &str) -> Arc<dyn Fn(&str) -> bool + Send + Sync> {
    let list: Vec<String> = deny.and_then(|p| std::fs::read_to_string(p).ok()).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect()).unwrap_or_default();
    let home = home.trim().trim_end_matches('/').to_string();
    Arc::new(move |text: &str| {
        list.iter().any(|d| text.contains(d.as_str())) || (home.len() >= 4 && text.contains(home.as_str())) || foreign_home_path(text) || emails_other_than_noreply(text)
    })
}
