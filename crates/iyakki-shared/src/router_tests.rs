use super::*;

#[test]
fn budget_validate_ok() {
    let budget = Budget { max_tokens: 100, max_calls: 10, max_attempts: 5, max_escalations: 2 };
    assert!(budget.validate().is_ok());
}

#[test]
fn budget_validate_zero_tokens() {
    let budget = Budget { max_tokens: 0, max_calls: 10, max_attempts: 5, max_escalations: 2 };
    assert_eq!(budget.validate(), Err("the budget needs at least 1 token, 1 call and 1 attempt".into()));
}

#[test]
fn budget_validate_zero_calls() {
    let budget = Budget { max_tokens: 100, max_calls: 0, max_attempts: 5, max_escalations: 2 };
    assert_eq!(budget.validate(), Err("the budget needs at least 1 token, 1 call and 1 attempt".into()));
}

#[test]
fn budget_validate_zero_attempts() {
    let budget = Budget { max_tokens: 100, max_calls: 10, max_attempts: 0, max_escalations: 2 };
    assert_eq!(budget.validate(), Err("the budget needs at least 1 token, 1 call and 1 attempt".into()));
}

#[test]
fn budget_validate_too_many_tokens() {
    let budget = Budget { max_tokens: HARD_TOKENS + 1, max_calls: 10, max_attempts: 5, max_escalations: 2 };
    assert!(budget.validate().is_err());
}

#[test]
fn budget_validate_too_many_calls() {
    let budget = Budget { max_tokens: 100, max_calls: HARD_CALLS + 1, max_attempts: 5, max_escalations: 2 };
    assert!(budget.validate().is_err());
}

#[test]
fn budget_validate_too_many_attempts() {
    let budget = Budget { max_tokens: 100, max_calls: 10, max_attempts: HARD_ATTEMPTS + 1, max_escalations: 2 };
    assert!(budget.validate().is_err());
}

#[test]
fn budget_validate_too_many_escalations() {
    let budget = Budget { max_tokens: 100, max_calls: 10, max_attempts: 5, max_escalations: HARD_ESCALATIONS + 1 };
    assert!(budget.validate().is_err());
}

#[test]
fn router_config_default() {
    let config = RouterConfig::default();
    assert_eq!(config.enabled, false);
    assert_eq!(config.strategy, DEFAULT_STRATEGY);
    assert_eq!(config.max_zone, Zone::Internet);
    assert_eq!(config.budget, Budget::default());
    assert_eq!(config.planner, None);
    assert_eq!(config.overrides, BTreeMap::<String, ProfileOverride>::new());
    assert_eq!(config.daily_tokens, 0);
    assert_eq!(config.scoped, BTreeMap::<String, String>::new());
    assert_eq!(config.parallel, 1);
}

#[test]
fn default_name_returns_default_strategy() {
    assert_eq!(default_name(), DEFAULT_STRATEGY);
}

#[test]
fn internet_returns_internet_zone() {
    assert_eq!(internet(), Zone::Internet);
}

#[test]
fn one_returns_one() {
    assert_eq!(one(), 1);
}

#[test]
fn is_one_returns_true_for_one() {
    assert_eq!(is_one(&1), true);
}

#[test]
fn is_one_returns_false_for_two() {
    assert_eq!(is_one(&2), false);
}

#[test]
fn is_zero_u64_returns_true_for_zero() {
    assert_eq!(is_zero_u64(&0), true);
}

#[test]
fn is_zero_u64_returns_false_for_one() {
    assert_eq!(is_zero_u64(&1), false);
}
