//! F-SDK-7410: the model list read from the installed CLI's own help text (`copilot help`): the description of the `--model` option names the ids it
//! accepts ("choices" of the option parser, quoted or in backticks, or a comma list after "one of"). Nothing is guessed: a help text with no such option,
//! an option with no ids and an id that is not a plain id (see `valid_model_id`) give nothing for that id. This is the fallback when the ACP server
//! (`acp.rs`) cannot answer; the ACP list of the signed-in plan wins when both answer. The CLI's help gives no context size or cost, so none is shown.
//! To remove: this file, `ExternalAgent::list_models_help` and its use in `refresh_now`.

use super::{valid_model_id, ModelInfo, ModelSource};
use crate::wsexec::Runner;

/// Run the help command (`argv`, a short timeout, a capped output) and read its models; nothing when it fails or names none.
pub fn run(cwd: &std::path::Path, argv: &[String]) -> Vec<ModelInfo> {
    let o = crate::wsexec::System.run(cwd, argv, &[], std::time::Duration::from_secs(10), 64 * 1024, None);
    if o.ok() {
        // some CLIs print their help on the error stream
        let both = format!("{}\n{}", o.stdout, o.stderr);
        parse_model_option(&both)
    } else {
        Vec::new()
    }
}

/// The ids named in the description of the `--model` option of `help`, in order, each once (at most 80).
pub fn parse_model_option(help: &str) -> Vec<ModelInfo> {
    let Some(block) = option_block(help) else { return Vec::new() };
    // with a marker ("choices:", "one of:", "models:", "available:") the list is what follows it up to the closing bracket; without one only quoted ids count
    let lower = block.to_ascii_lowercase();
    let marker = ["choices:", "one of:", "models:", "available:", "one of"].iter().filter_map(|m| lower.find(m).map(|i| i + m.len())).min();
    let (region, marked) = match marker {
        Some(i) => (block[i..].split(')').next().unwrap_or(""), true),
        None => (block.as_str(), false),
    };
    let words: Vec<String> = if marked {
        // items are told apart by commas and "and" / "or"; a quoted item with a space in it is not an id and is dropped below
        region.replace(" and ", ",").replace(" or ", ",").split(',').map(|w| w.trim().trim_matches(|c: char| matches!(c, ' ' | '`' | '"' | '.' | ';' | ':' | '(' | ')')).to_string()).collect()
    } else {
        quoted_words(region)
    };
    let mut out: Vec<ModelInfo> = Vec::new();
    for w in words {
        if valid_model_id(&w) && !out.iter().any(|m| m.id == w) {
            out.push(ModelInfo::new(&w, &w, "", ModelSource::Cli));
            if out.len() >= 80 {
                break;
            }
        }
    }
    out
}

/// The text of the `--model` option: its line and the lines under it that go on with the description (up to the next option or an empty line).
fn option_block(help: &str) -> Option<String> {
    let mut lines = help.lines();
    let first = lines.find(|l| {
        let t = l.trim_start();
        t.starts_with('-') && l.find("--model").is_some_and(|i| l[i + 7..].chars().next().is_none_or(|c| matches!(c, ' ' | '<' | '[' | '=' | ',')))
    })?;
    let mut text = first[first.find("--model")? + 7..].to_string();
    for l in lines {
        let t = l.trim();
        if t.is_empty() || t.starts_with('-') {
            break;
        }
        text.push(' ');
        text.push_str(t);
    }
    Some(text)
}

/// The parts of `s` between double quotes or between backticks, in order.
fn quoted_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut open: Option<(char, String)> = None;
    for c in s.chars() {
        match (&mut open, c) {
            (None, '"' | '`') => open = Some((c, String::new())),
            (Some((q, _)), c) if c == *q => {
                if let Some((_, w)) = open.take() {
                    out.push(w.trim().to_string());
                }
            }
            (Some((_, w)), c) => w.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(h: &str) -> Vec<String> {
        parse_model_option(h).into_iter().map(|m| m.id).collect()
    }

    const HELP: &str = "Usage: copilot [options] [command]\n\nOptions:\n  -h, --help          display help\n  --model <model>     Set the AI model to use (choices: \"claude-sonnet-5.5\", \"gpt-6.1-sol\",\n                      \"gemini-4-neon\", \"auto\")\n  --allow-all-tools   Allow all tools\n  --resume            Resume\n";

    #[test]
    fn the_quoted_choices_of_the_model_option_are_read_over_its_wrapped_lines() {
        assert_eq!(ids(HELP), ["claude-sonnet-5.5", "gpt-6.1-sol", "gemini-4-neon", "auto"]);
        let m = parse_model_option(HELP);
        assert!(m.iter().all(|x| x.source == ModelSource::Cli));
    }

    #[test]
    fn backticked_ids_and_a_one_of_list_are_read_and_the_next_option_is_not() {
        let h = "Options:\n      --model <model>  Model to use, one of: gpt-6-sol, gpt-6-luna and `grok-4.7`.\n      --other <x>      Something `not-a-model`\n";
        assert_eq!(ids(h), ["gpt-6-sol", "gpt-6-luna", "grok-4.7"]);
    }

    #[test]
    fn a_help_with_no_model_option_or_no_ids_or_hostile_ids_gives_nothing() {
        assert!(ids("Usage: copilot\n  --help  show help\n").is_empty());
        assert!(ids("  --model <model>  The model to use\n").is_empty());
        assert_eq!(ids("  --model <model>  choices: \"--allow-all\", \"a b\", \"ok-id\"\n"), ["ok-id"]);
    }

    // the whole path with a made-up program that prints a help text, started the way `refresh_now` starts it
    #[cfg(unix)]
    #[test]
    fn a_made_up_program_prints_its_help_and_the_models_come_back_through_the_real_process_path() {
        let argv = vec!["sh".to_string(), "-c".to_string(), "printf '%s\\n' '  --model <model>  choices: \"gpt-6-sol\", \"auto\"'".to_string()];
        let m = run(&std::env::temp_dir(), &argv);
        assert_eq!(m.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["gpt-6-sol", "auto"]);
        // a program that fails or is not there gives nothing
        assert!(run(&std::env::temp_dir(), &["sh".to_string(), "-c".to_string(), "exit 3".to_string()]).is_empty());
        assert!(run(&std::env::temp_dir(), &["/no/such/program".to_string()]).is_empty());
    }

    #[test]
    fn a_repeat_is_once_and_the_list_is_capped() {
        assert_eq!(ids("  --model <m>  choices: \"a1\", \"a1\", \"b2\"\n"), ["a1", "b2"]);
        let many: Vec<String> = (0..120).map(|i| format!("\"m{i}\"")).collect();
        assert_eq!(ids(&format!("  --model <m>  choices: {}\n", many.join(", "))).len(), 80);
    }
}
