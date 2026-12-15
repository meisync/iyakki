//! Types moved out of `iyakki_agent::browsershort` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



/// Most short words a person keeps.
pub const MAX_WORDS: usize = 50;

pub const PROMPT_RULE: &str = "\nBROWSER SHORT WORDS: browser_short_words_list shows the person's own address-bar short words (a short word such as `yt` followed by search words opens that site's search). browser_short_words_add and browser_short_words_remove change them and ask the person each time. The address must be https (or http) and hold %s once, where the search words go. Built-in words (w, ddg, b, yt, gh, mdn, rs) stay unless the person defines the same word.";

/// A short word is one to twelve lowercase letters or digits; the address must be https (or http) and hold `%s` once. Anything else is refused.
pub fn valid(word: &str, template: &str) -> Result<(), String> {
    if word.is_empty() || word.len() > 12 || !word.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
        return Err("a short word is 1 to 12 lowercase letters or digits".into());
    }
    if !(template.starts_with("https://") || template.starts_with("http://")) || template.len() > 300 || template.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("the address must start with https:// and hold no spaces".into());
    }
    if template.matches("%s").count() != 1 {
        return Err("the address must hold %s once, where the search words go".into());
    }
    Ok(())
}
