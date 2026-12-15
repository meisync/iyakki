//! F-SDK-807 (2026-12-02, lane M1): variables in the CSS-like text. A `:root { --name: value; }` block names values; `var(--name)` stands for one in any
//! later value (the `skin` and `theme` blocks and the selector blocks). Read once, strictly: an unknown or later-defined name is an error with its line and
//! column, at most 32 variables of at most 64 characters, and the text written back (`to_css`) has the values in place (no variable is kept). Written before
//! the code (TDD-RULE). To remove: this file, its `mod` line in lib.rs, the `:root` handling and `resolve` in `stylesheet.rs`.

use crate::stylesheet::{parse, to_css};

const WITH: &str = ":root { --brand: #b79cff; --lit: 1.5; }\nskin { base: futuristic; glow: var(--lit); pair: var(--brand), cyan; }\ntheme { name: Dusk; base: dark; accent: var(--brand); }\n";
const WITHOUT: &str = "skin { base: futuristic; glow: 1.5; pair: #b79cff, cyan; }\ntheme { name: Dusk; base: dark; accent: #b79cff; }\n";

#[test]
fn a_variable_stands_for_its_value_in_the_skin_block_and_the_theme_block() {
    let a = parse(WITH).unwrap_or_else(|e| panic!("{e:?}"));
    let b = parse(WITHOUT).unwrap();
    assert_eq!(to_css(&a.skin), to_css(&b.skin), "the same skin");
    assert_eq!(a.theme.unwrap().accent, b.theme.unwrap().accent, "the same theme colour");
}

#[test]
fn a_variable_is_usable_in_a_selector_block_and_in_the_value_of_a_later_variable() {
    let t = ":root { --glowy: 2; --twice: var(--glowy); }\nbutton.primary:hover { glow: var(--twice); }\n";
    let a = parse(t).unwrap_or_else(|e| panic!("{e:?}"));
    let b = parse("button.primary:hover { glow: 2; }\n").unwrap();
    assert_eq!(to_css(&a.skin), to_css(&b.skin));
}

#[test]
fn the_text_written_back_has_the_values_in_place_and_reads_again() {
    let a = parse(WITH).unwrap();
    let out = to_css(&a.skin);
    assert!(!out.contains("var(") && !out.contains(":root"), "{out}");
    assert!(parse(&out).is_ok());
}

#[test]
fn an_unknown_variable_and_one_used_before_it_is_defined_are_refused_with_their_place() {
    let e = parse("skin { glow: var(--nope); }").unwrap_err();
    assert!(e.iter().any(|x| x.line == 1 && x.msg.contains("--nope") && x.msg.contains("not defined")), "{e:?}");
    let e = parse("skin { glow: var(--late); }\n:root { --late: 1; }\n").unwrap_err();
    assert!(e.iter().any(|x| x.line == 1 && x.msg.contains("--late")), "defined later is not defined yet: {e:?}");
}

#[test]
fn a_root_block_takes_only_names_that_start_with_two_dashes_and_a_closed_var_call() {
    let e = parse(":root { brand: #fff; }").unwrap_err();
    assert!(e.iter().any(|x| x.msg.contains("--")), "{e:?}");
    let e = parse(":root { --a: 1; }\nskin { glow: var(--a; }").unwrap_err();
    assert!(!e.is_empty());
    let e = parse(":root { --a b: 1; }").unwrap_err();
    assert!(!e.is_empty(), "a name is letters, digits, - and _");
}

#[test]
fn the_number_and_the_length_of_variables_are_limited() {
    let many: String = (0..33).map(|i| format!("--v{i}: 1;")).collect::<Vec<_>>().join(" ");
    let e = parse(&format!(":root {{ {many} }}")).unwrap_err();
    assert!(e.iter().any(|x| x.msg.contains("32")), "{e:?}");
    let long = format!(":root {{ --x: {}; }}", "9".repeat(65));
    assert!(parse(&long).is_err());
}

#[test]
fn hostile_input_never_panics() {
    for t in [":root", ":root {", ":root { --", ":root { --a:", "skin { glow: var(", "skin { glow: var(--", "skin { glow: var(--a)", ":root { --a: var(--a); }", "var(--a)", &"var(".repeat(2000)] {
        let _ = parse(t);
    }
}
