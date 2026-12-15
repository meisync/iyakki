//! Spotting a credential in text a person is about to send to the assistant (an API key, a token, a private key, a
//! password given after `password:`). The chat does not send such a message as written: it offers to put the value in the
//! person's vault and sends a placeholder instead. The detector errs on the side of ordinary words: "my password is hard to
//! remember" is not a credential.

pub mod redact;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// What it looks like: `API key`, `GitHub token`, `private key`, `password`, …
    pub what: &'static str,
    /// The secret value (kept only in memory, to offer it to the vault form).
    pub value: String,
    /// The text with every credential replaced by [`PLACEHOLDER`].
    pub redacted: String,
}

pub const PLACEHOLDER: &str = "[credential removed - to be stored in the vault]";

fn is_tokch(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '/' | '=')
}

/// Spans (byte start, end) of whitespace-separated words, with surrounding quotes and brackets cut off.
fn spans(text: &str) -> Vec<(usize, usize)> {
    let mut v = vec![];
    let mut start = None;
    for (i, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                let w = &text[s..i];
                let lead = w.len() - w.trim_start_matches(['"', '\'', '(', '<', '[', '`', '{']).len();
                let trail = w.len() - w.trim_end_matches(['"', '\'', ')', '>', ']', '`', ',', ';', '.', '}']).len();
                if s + lead < i - trail {
                    v.push((s + lead, i - trail));
                }
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    v
}

fn run_len(s: &str, ok: impl Fn(char) -> bool) -> usize {
    s.chars().take_while(|c| ok(*c)).count()
}

/// A prefixed key format: (prefix, what, minimum characters after the prefix, allowed characters).
fn prefixed(w: &str) -> Option<&'static str> {
    let alnum_ = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let rules: &[(&str, &str, usize, fn(char) -> bool)] = &[
        ("sk-", "API key", 20, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        ("ghp_", "GitHub token", 20, |c| c.is_ascii_alphanumeric() || c == '_'),
        ("gho_", "GitHub token", 20, |c| c.is_ascii_alphanumeric() || c == '_'),
        ("ghu_", "GitHub token", 20, |c| c.is_ascii_alphanumeric() || c == '_'),
        ("ghs_", "GitHub token", 20, |c| c.is_ascii_alphanumeric() || c == '_'),
        ("github_pat_", "GitHub token", 20, |c| c.is_ascii_alphanumeric() || c == '_'),
        ("AKIA", "AWS access key", 16, |c| c.is_ascii_uppercase() || c.is_ascii_digit()),
        ("ASIA", "AWS access key", 16, |c| c.is_ascii_uppercase() || c.is_ascii_digit()),
        ("AIza", "Google API key", 30, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        ("xapp-", "Slack token", 10, |c| c.is_ascii_alphanumeric() || c == '-'),
        ("eyJ", "JSON web token", 30, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'),
        // model providers and common services (their own prefixes; the random part must be long, so a word such as "hf_model" is not a key)
        ("nvapi-", "NVIDIA API key", 30, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        ("gsk_", "Groq API key", 30, |c| c.is_ascii_alphanumeric()),
        ("hf_", "Hugging Face token", 30, |c| c.is_ascii_alphanumeric()),
        ("pplx-", "Perplexity API key", 30, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        ("xai-", "xAI API key", 30, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        ("r8_", "Replicate token", 30, |c| c.is_ascii_alphanumeric()),
        ("glpat-", "GitLab token", 20, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        ("ghr_", "GitHub token", 20, |c| c.is_ascii_alphanumeric() || c == '_'),
        ("npm_", "npm token", 30, |c| c.is_ascii_alphanumeric()),
        ("sk_live_", "Stripe key", 16, |c| c.is_ascii_alphanumeric()),
        ("rk_live_", "Stripe key", 16, |c| c.is_ascii_alphanumeric()),
        ("SG.", "SendGrid key", 40, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'),
        ("dop_v1_", "DigitalOcean token", 40, |c| c.is_ascii_hexdigit()),
        ("shpat_", "Shopify token", 30, |c| c.is_ascii_hexdigit()),
        ("ya29.", "Google OAuth token", 40, |c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'),
    ];
    let _ = alnum_;
    for &(p, what, min, ok) in rules {
        if let Some(rest) = w.strip_prefix(p) {
            if run_len(rest, ok) >= min && (p != "eyJ" || rest.matches('.').count() >= 2) {
                return Some(what);
            }
        }
    }
    if let Some(rest) = ["xoxb-", "xoxp-", "xoxa-", "xoxs-", "xoxr-"].iter().find_map(|p| w.strip_prefix(p)) {
        if run_len(rest, |c| c.is_ascii_alphanumeric() || c == '-') >= 10 {
            return Some("Slack token");
        }
    }
    None
}

fn has_digit(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
}

/// Random-looking: long, one run of token characters, letters and digits mixed (or hex).
fn random_like(v: &str, min: usize) -> bool {
    if v.chars().count() < min || !v.chars().all(is_tokch) || v.starts_with('/') || v.contains("://") {
        return false;
    }
    let hex = v.len() >= 32 && v.chars().all(|c| c.is_ascii_hexdigit());
    let up = v.chars().any(|c| c.is_ascii_uppercase());
    let lo = v.chars().any(|c| c.is_ascii_lowercase());
    hex || (has_digit(v) && (up || lo) && v.chars().filter(|c| c.is_ascii_digit()).count() >= 2)
}

/// A value given explicitly (`password: x`, `token=x`).
fn explicit_value(v: &str) -> bool {
    let n = v.chars().count();
    // a reference to another variable (`$DB_PASSWORD`, `${TOKEN}`) is not a value
    if n < 6 || v.chars().any(char::is_whitespace) || v.starts_with('$') {
        return false;
    }
    let digit = has_digit(v);
    let sym = v.chars().any(|c| !c.is_alphanumeric());
    let mixed = v.chars().any(|c| c.is_uppercase()) && v.chars().any(|c| c.is_lowercase());
    digit || sym || (mixed && n >= 8)
}

const KEYWORDS: &[&str] = &["password", "passwd", "pwd", "passphrase", "secret", "token", "apikey", "api_key", "api-key", "credential", "credentials", "bearer"];

/// A label that names a secret: one of the [`KEYWORDS`], or a variable or JSON name that ends in one (`DB_PASSWORD`, `"client_secret"`,
/// `OPENAI_API_KEY`, `aws_secret_access_key`).
fn secret_name(name: &str) -> bool {
    // a command-line flag (`--password`) is its name; so is a variable with no underscore (`PGPASSWORD`, `MYSQLPASSWD`)
    let n = name.trim_matches(|c: char| matches!(c, ':' | '=' | '"' | '\'' | '`')).trim_start_matches('-').to_lowercase();
    if KEYWORDS.contains(&n.as_str()) || (n.len() > 8 && (n.ends_with("password") || n.ends_with("passwd"))) {
        return true;
    }
    // a header name (`X-API-Key`, `x-auth-token`, `X-Amz-Security-Token`)
    if n.contains('-') && ["-api-key", "-apikey", "-token", "-secret", "-password", "-passwd", "-secret-key", "-access-key", "-private-key", "-passphrase"].iter().any(|k| n.ends_with(k)) {
        return true;
    }
    n.contains('_') && ["_password", "_passwd", "_secret", "_token", "_api_key", "_apikey", "_secret_key", "_access_key", "_private_key", "_passphrase"].iter().any(|k| n.ends_with(k))
}

fn keyword_of(w: &str, prev: Option<&str>) -> bool {
    let w = w.trim_end_matches([':', '=', '"', '\'']).to_lowercase();
    if secret_name(&w) {
        return true;
    }
    // `Authorization: Basic <base64 of user:password>`
    if w == "basic" && prev.is_some_and(|p| p.eq_ignore_ascii_case("authorization:")) {
        return true;
    }
    w == "key" && matches!(prev.map(str::to_lowercase).as_deref(), Some("api" | "secret" | "access" | "private"))
}

/// True when the word starting at `at` follows the word `machine` or `login` in the same entry (a netrc entry is one line or
/// several lines up to the next blank line).
fn netrc_line(text: &str, at: usize) -> bool {
    let before = &text[..at];
    let entry = before.rfind("\n\n").map_or(before, |i| &before[i + 2..]);
    entry.split_whitespace().any(|w| matches!(w.to_lowercase().as_str(), "machine" | "login"))
}

/// Look for a credential in `text`. `None` when it looks like ordinary writing.
pub fn detect(text: &str) -> Option<Found> {
    // a private key block takes everything from its header to its footer
    if let Some(a) = text.find("-----BEGIN ").filter(|a| text[*a..].lines().next().is_some_and(|l| l.contains("PRIVATE KEY"))) {
        let end = text[a..].find("-----END ").and_then(|e| text[a + e + 9..].find("-----").map(|f| a + e + 9 + f + 5)).unwrap_or(text.len());
        let value = text[a..end].to_string();
        let redacted = format!("{}{}{}", &text[..a], PLACEHOLDER, &text[end..]);
        return Some(Found { what: "private key", value, redacted });
    }
    let sp = spans(text);
    let mut hits: Vec<(usize, usize, &'static str)> = vec![];
    for (k, &(s, e)) in sp.iter().enumerate() {
        let w = &text[s..e];
        if let Some(what) = prefixed(w) {
            hits.push((s, e, what));
            continue;
        }
        // user:password@host in an address
        if let Some(i) = w.find("://") {
            let rest = &w[i + 3..];
            if let Some((cred, _)) = rest.split_once('@') {
                if let Some((_, pw)) = cred.split_once(':') {
                    if pw.chars().count() >= 4 {
                        let ps = s + i + 3 + cred.find(':').unwrap_or(0) + 1;
                        hits.push((ps, ps + pw.len(), "password"));
                        continue;
                    }
                }
            }
            // a secret in the query of an address (`?api_key=...&next=/home`)
            if let Some(qpos) = rest.find('?') {
                let mut at = s + i + 3 + qpos + 1;
                for pair in rest[qpos + 1..].split('&') {
                    if let Some((name, val)) = pair.split_once('=') {
                        if secret_name(name) && (explicit_value(val) || random_like(val, 16)) {
                            let n = name.to_lowercase();
                            let what = if n.contains("pass") || n.contains("pwd") { "password" } else if n.contains("key") { "API key" } else { "token" };
                            hits.push((at + name.len() + 1, at + pair.len(), what));
                        }
                    }
                    at += pair.len() + 1;
                }
            }
            continue;
        }
        // `curl -u user:secret`, `--user user:secret`
        if matches!(w, "-u" | "--user") {
            if let Some(&(a, b)) = sp.get(k + 1) {
                let v = &text[a..b];
                if let Some((_, pw)) = v.split_once(':').filter(|_| !v.contains("://")) {
                    if explicit_value(pw) {
                        hits.push((b - pw.len(), b, "password"));
                    }
                }
            }
            continue;
        }
        // a keyword followed by a value: `password: x`, `token = x`, `api key is x`
        let prev = k.checked_sub(1).map(|p| &text[sp[p].0..sp[p].1]);
        if keyword_of(w, prev) || (w.contains('=') || w.contains(':')) && {
            let (name, _) = w.split_once(['=', ':']).unwrap_or((w, ""));
            keyword_of(name, prev)
        } {
            // a command-line flag (`--password x`) and the word after `Authorization: Basic` are labels with the value next
            let (mut sep, mut inline) = (w.ends_with(':') || w.ends_with('=') || w.starts_with('-') || w.eq_ignore_ascii_case("basic"), None);
            if let Some((name, val)) = w.split_once(['=', ':']) {
                if !val.is_empty() && secret_name(name) {
                    inline = Some((s + name.len() + 1, e));
                    sep = true;
                }
            }
            let mut j = k + 1;
            let mut natural = false;
            if inline.is_none() {
                // skip a lone `:`/`=` or the word `is`
                while let Some(&(a, b)) = sp.get(j) {
                    match &text[a..b] {
                        ":" | "=" => sep = true,
                        x if x.eq_ignore_ascii_case("is") => natural = true,
                        _ => break,
                    }
                    j += 1;
                }
            }
            let cand = inline.or_else(|| sp.get(j).copied());
            if let Some((a, b)) = cand {
                let v = &text[a..b];
                if let Some(known) = prefixed(v) {
                    hits.push((a, b, known));
                    continue;
                }
                // netrc style (`machine nas.local login bob password S3cret!`): a `password` word after `machine` or `login` on the
                // same line is a label even without a separator
                let netrc = !sep && !natural && matches!(w.to_lowercase().as_str(), "password" | "passwd") && netrc_line(text, s);
                let ok = if (sep && !natural) || netrc { explicit_value(v) || random_like(v, 16) } else { random_like(v, 16) };
                if ok && !KEYWORDS.contains(&v.to_lowercase().as_str()) {
                    let what = if w.to_lowercase().starts_with("pass") || w.to_lowercase().starts_with("pwd") { "password" } else if w.to_lowercase().contains("key") || prev.is_some_and(|p| p.eq_ignore_ascii_case("api")) { "API key" } else { "token" };
                    hits.push((a, b, what));
                }
            }
            continue;
        }
        // a long hex string or a long mixed-case run is a key even without a label
        if w.len() >= 40 && random_like(w, 40) && w.chars().any(|c| c.is_ascii_uppercase()) == w.chars().any(|c| c.is_ascii_lowercase()) || (w.len() >= 40 && w.chars().all(|c| c.is_ascii_hexdigit())) {
            hits.push((s, e, "secret key"));
        }
    }
    let &(s, e, what) = hits.first()?;
    let mut redacted = String::new();
    let mut at = 0;
    hits.sort();
    hits.dedup();
    for (a, b, _) in &hits {
        if *a >= at {
            redacted.push_str(&text[at..*a]);
            redacted.push_str(PLACEHOLDER);
            at = *b;
        }
    }
    redacted.push_str(&text[at..]);
    Some(Found { what, value: text[s..e].to_string(), redacted })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn well_known_key_formats_are_caught_and_redacted() {
        for (t, what) in [
            ("use sk-proj-abcDEF1234567890abcdefGHIJ for the api", "API key"),
            ("here: ghp_abcdefghijklmnopqrstuvwxyz0123456789", "GitHub token"),
            ("token xoxb-1234567890-abcdefghij", "Slack token"),
            ("my aws key AKIAIOSFODNN7EXAMPLE ok", "AWS access key"),
            ("AIzaSyA1234567890abcdefghijklmnopqrstuv", "Google API key"),
            ("jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnop", "JSON web token"),
        ] {
            let f = detect(t).unwrap_or_else(|| panic!("{t}"));
            assert_eq!(f.what, what, "{t}");
            assert!(f.redacted.contains(PLACEHOLDER) && !f.redacted.contains(&f.value), "{t}: {}", f.redacted);
            assert!(t.contains(&f.value));
        }
        let f = detect("-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\nAAAA\n-----END OPENSSH PRIVATE KEY----- thanks").unwrap();
        assert_eq!(f.what, "private key");
        assert_eq!(f.redacted, format!("{PLACEHOLDER} thanks"));
    }

    #[test]
    fn labelled_values_are_caught() {
        let f = detect("password: hunter2!").unwrap();
        assert_eq!((f.what, f.value.as_str()), ("password", "hunter2!"));
        assert_eq!(detect("my login is bob and password=Tr0ub4dor&3").unwrap().value, "Tr0ub4dor&3");
        assert_eq!(detect("api key: 9f8e7d6c5b4a39281706f5e4d3c2b1a0").unwrap().what, "API key");
        assert_eq!(detect("the token is a1b2c3d4e5f6a7b8c9d0").unwrap().what, "token");
        assert_eq!(detect("connect to https://bob:s3cretPw@nas.local/share").unwrap().what, "password");
        assert!(detect("Authorization: Bearer abc123def456ghi789jkl").is_some());
        assert_eq!(detect("0123456789abcdef0123456789abcdef01234567").unwrap().what, "secret key");
    }

    #[test]
    fn ordinary_writing_is_left_alone() {
        for t in [
            "my password is hard to remember",
            "I forgot my password again",
            "how do I reset a password?",
            "the token is valid for an hour",
            "password: secret",
            "what is an api key?",
            "play a kutthu song",
            "set a secret santa reminder",
            "the key to success is practice",
            "open /home/me/Music/Albums/The_Best_Of_The_Year_2024_Collection_Volume_3.mp3",
            "see https://example.com/a/very/long/path/with/many/parts/and/more/parts/here",
            "sk-",
            "bearer of bad news",
            "version 2.4.1-beta3 is out",
            "",
        ] {
            assert_eq!(detect(t), None, "{t}");
        }
    }

    /// The shapes people paste: .env lines, JSON, shell commands, headers, connection strings. All values are made up.
    #[test]
    fn pasted_config_formats_are_caught_and_their_neighbours_are_not() {
        for (t, value) in [
            ("DB_PASSWORD=Tr0ub4dor&3xyz", "Tr0ub4dor&3xyz"),
            ("export OPENAI_API_KEY=abcd1234efgh5678ijkl9012", "abcd1234efgh5678ijkl9012"),
            ("AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"),
            ("{\"password\": \"hunter2!xyz\", \"user\": \"bob\"}", "hunter2!xyz"),
            ("{\"client_secret\": \"a1b2c3d4e5f6a7b8c9d0e1f2\"}", "a1b2c3d4e5f6a7b8c9d0e1f2"),
            ("curl -H \"Authorization: Bearer abc123def456ghi789jkl\" https://x.example/api", "abc123def456ghi789jkl"),
            ("postgres://admin:S3cr3tPass@db.internal:5432/app", "S3cr3tPass"),
            ("machine nas.local login bob password Tr0ub4dor&3", "Tr0ub4dor&3"),
            ("machine nas.local\n  login bob\n  password hunter2!xyz", "hunter2!xyz"),
        ] {
            let f = detect(t).unwrap_or_else(|| panic!("not found: {t}"));
            assert!(f.value.contains(value) || value.contains(&f.value), "{t}: found {:?}", f.value);
            assert!(!f.redacted.contains(value), "{t}: {}", f.redacted);
        }
        for t in ["DB_PASSWORD=", "export DB_PASSWORD=$DB_PASSWORD", "{\"password\": \"\"}", "TOKEN_COUNT=4096", "client_secret: <your secret here>", "set API_KEY_FILE=/etc/app/key.txt", "the password field is required", "my login password is hard to remember", "login password manager notes", "machine password policy"] {
            assert_eq!(detect(t), None, "{t}");
        }
    }

    /// Made-up values with the shape of each provider's key (never a real one).
    #[test]
    fn model_provider_and_service_keys_are_found_by_their_prefix_and_their_names_are_not() {
        let rnd = "aB3dE5fG7hJ9kL2mN4pQ6rS8tU0vW1xY3zA5bC7dE9fG1hJ3kL5";
        for (prefix, what) in [
            ("nvapi-", "NVIDIA API key"),
            ("gsk_", "Groq API key"),
            ("hf_", "Hugging Face token"),
            ("pplx-", "Perplexity API key"),
            ("xai-", "xAI API key"),
            ("r8_", "Replicate token"),
            ("glpat-", "GitLab token"),
            ("npm_", "npm token"),
            ("sk_live_", "Stripe key"),
            ("ya29.", "Google OAuth token"),
        ] {
            let key = format!("{prefix}{rnd}");
            let f = detect(&format!("use {key} for the provider")).unwrap_or_else(|| panic!("{prefix} is not found"));
            assert_eq!(f.what, what, "{prefix}");
            assert!(!f.redacted.contains(&key) && f.redacted.contains(PLACEHOLDER), "{prefix}: {}", f.redacted);
            assert_eq!(f.value, key);
        }
        // a key inside the Python snippet people paste
        let snippet = format!("client = OpenAI(\n  base_url = \"https://integrate.api.nvidia.com/v1\",\n  api_key = \"nvapi-{rnd}\"\n)");
        let f = detect(&snippet).expect("the key in a pasted snippet");
        assert!(!f.redacted.contains(rnd), "{}", f.redacted);
        // the prefixes alone, short words and model names are ordinary writing
        for t in ["the hf_model folder", "use nvapi- keys from build.nvidia.com", "gsk_ is the Groq prefix", "xai-grok is a model name", "npm_config", "pick glpat- for GitLab", "sk_live_ keys"] {
            assert_eq!(detect(t), None, "{t}");
        }
    }

    /// More of what gets pasted: command-line flags, a name with no underscore, an address with the secret in its query, and a message
    /// that holds two secrets. All values are made up.
    #[test]
    fn flags_unseparated_names_query_strings_and_two_secrets_in_one_message_are_all_removed() {
        for (t, value) in [
            ("mysql -u root --password=Tr0ub4dor&3xyz mydb", "Tr0ub4dor&3xyz"),
            ("PGPASSWORD=Tr0ub4dor&3xyz psql -h db", "Tr0ub4dor&3xyz"),
            ("curl https://api.example.com/v1/items?api_key=abcd1234efgh5678ijkl9012", "abcd1234efgh5678ijkl9012"),
            ("open https://x.example/cb?state=1&access_token=a1b2c3d4e5f6a7b8c9d0e1f2&next=/home", "a1b2c3d4e5f6a7b8c9d0e1f2"),
            ("wget \"https://x.example/get?password=Tr0ub4dor&3xyz\"", "Tr0ub4dor"),
        ] {
            let f = detect(t).unwrap_or_else(|| panic!("not found: {t}"));
            assert!(f.value.contains(value) || value.contains(&f.value), "{t}: found {:?}", f.value);
            assert!(!f.redacted.contains(value), "{t}: {}", f.redacted);
            assert!(f.redacted.contains(PLACEHOLDER), "{t}");
        }
        // two secrets in one message: the first is reported, both are gone from the redacted text
        let two = "password: Tr0ub4dor&3xyz and the key ghp_abcdefghijklmnopqrstuvwxyz0123456789 too";
        let f = detect(two).unwrap();
        assert!(!f.redacted.contains("Tr0ub4dor") && !f.redacted.contains("ghp_"), "{}", f.redacted);
        assert_eq!(f.redacted.matches(PLACEHOLDER).count(), 2, "{}", f.redacted);
        // neighbours that are not secrets stay readable
        for t in [
            "mysql --password=$DB_PASSWORD mydb",
            "backup --password-file=/etc/backup/pass.txt now",
            "open https://example.com/list?page=2&sort=asc",
            "open https://example.com/list?token_count=4096",
            "PGPASSWORD= psql",
        ] {
            assert_eq!(detect(t), None, "{t}");
        }
    }

    /// Headers and command-line forms that carry a secret in a separate word: a dashed header name, `Authorization: Basic`, a flag
    /// with its value after a space, `curl -u user:secret`. All values are made up.
    #[test]
    fn dashed_header_names_basic_authorization_spaced_flags_and_user_flags_are_removed() {
        for (t, value) in [
            ("curl -H \"X-API-Key: abcd1234efgh5678ijkl9012\" https://x.example/api", "abcd1234efgh5678ijkl9012"),
            ("curl -H 'x-auth-token: a1b2c3d4e5f6a7b8c9d0e1f2' https://x.example", "a1b2c3d4e5f6a7b8c9d0e1f2"),
            ("Authorization: Basic dXNlcjpUcjB1YjRkb3ImM3h5eg==", "dXNlcjpUcjB1YjRkb3ImM3h5eg=="),
            ("mysql --user root --password Tr0ub4dor&3xyz mydb", "Tr0ub4dor&3xyz"),
            ("tool --token a1b2c3d4e5f6a7b8c9d0e1f2 run", "a1b2c3d4e5f6a7b8c9d0e1f2"),
            ("curl -u admin:S3cr3tPassw0rd https://nas.local/api", "S3cr3tPassw0rd"),
            ("curl --user admin:S3cr3tPassw0rd https://nas.local/api", "S3cr3tPassw0rd"),
        ] {
            let f = detect(t).unwrap_or_else(|| panic!("not found: {t}"));
            assert!(f.value.contains(value) || value.contains(&f.value), "{t}: found {:?}", f.value);
            assert!(!f.redacted.contains(value), "{t}: {}", f.redacted);
            assert!(f.redacted.contains(PLACEHOLDER), "{t}");
        }
        // neighbours that are not secrets stay readable
        for t in [
            "docker run -u 1000:1000 alpine",
            "docker run -u root:wheel alpine",
            "useradd -u 1001 bob",
            "curl -H \"Accept: application/json\" https://x.example/api",
            "curl -H \"X-Request-Id: 7f3a9\" https://x.example/api",
            "the basic idea is simple",
            "Authorization: Basic",
            "mysql --password-file /etc/my.pass mydb",
            "tool --token $TOKEN run",
            "tool --token-count 4096 run",
        ] {
            assert_eq!(detect(t), None, "{t}");
        }
    }
}
