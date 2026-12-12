//! Mojang rule evaluation.
//!
//! Libraries and arguments carry lists of rules. A rule matches when its
//! `os` block and its `features` block both match the environment. Rules are
//! read in order and the last matching rule wins. When a list has no rule at
//! all, the entry is allowed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What a matching rule does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Allow,
    Deny,
}

fn default_action() -> Action {
    Action::Allow
}

/// The `os` block of a rule. Every field is optional; a missing field matches
/// anything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

/// One rule from a library or an argument list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default = "default_action")]
    pub action: Action,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<BTreeMap<String, bool>>,
}

/// The operating system values Mojang rules compare against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsInfo {
    /// `windows`, `osx` or `linux`.
    pub name: String,
    /// `x86`, `x86_64` or `arm64`.
    pub arch: String,
    /// The kernel version string, for example `10.0.22631`.
    pub version: String,
}

impl Default for OsInfo {
    fn default() -> Self {
        Self::current()
    }
}

impl OsInfo {
    /// The values for the machine this binary runs on.
    pub fn current() -> Self {
        Self {
            name: os_name(std::env::consts::OS),
            arch: os_arch(std::env::consts::ARCH),
            version: std::env::var("OS_VERSION").unwrap_or_default(),
        }
    }

    /// Values for a named platform, for tests and for rules of another OS.
    pub fn for_platform(name: &str, arch: &str, version: &str) -> Self {
        Self {
            name: name.to_string(),
            arch: arch.to_string(),
            version: version.to_string(),
        }
    }
}

fn os_name(value: &str) -> String {
    match value {
        "macos" => "osx".to_string(),
        other => other.to_string(),
    }
}

fn os_arch(value: &str) -> String {
    match value {
        "aarch64" => "arm64".to_string(),
        other => other.to_string(),
    }
}

/// The small set of game features rules may test.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Features {
    pub is_demo_user: bool,
    pub has_custom_resolution: bool,
}

impl Features {
    /// The value of one feature. An unknown feature is never on.
    pub fn get(&self, name: &str) -> Option<bool> {
        match name {
            "is_demo_user" => Some(self.is_demo_user),
            "has_custom_resolution" => Some(self.has_custom_resolution),
            _ => None,
        }
    }
}

/// Everything a rule can test.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Environment {
    pub os: OsInfo,
    pub features: Features,
}

impl Environment {
    pub fn new(os: OsInfo, features: Features) -> Self {
        Self { os, features }
    }

    pub fn for_platform(name: &str, arch: &str) -> Self {
        Self {
            os: OsInfo::for_platform(name, arch, ""),
            features: Features::default(),
        }
    }
}

impl Rule {
    /// True when this rule applies to the environment.
    pub fn applies(&self, env: &Environment) -> bool {
        if let Some(os) = &self.os {
            if let Some(name) = &os.name {
                if !name.is_empty() && name.to_lowercase() != env.os.name.to_lowercase() {
                    return false;
                }
            }
            if let Some(arch) = &os.arch {
                if !arch.is_empty() && !arch_matches(arch, &env.os.arch) {
                    return false;
                }
            }
            if let Some(version) = &os.version {
                if !version_matches(version, &env.os.version) {
                    return false;
                }
            }
        }
        if let Some(features) = &self.features {
            for (name, wanted) in features {
                let actual = env.features.get(name).unwrap_or(false);
                if actual != *wanted {
                    return false;
                }
            }
        }
        true
    }
}

fn arch_matches(pattern: &str, actual: &str) -> bool {
    if pattern == actual {
        return true;
    }
    pattern == "x86" && (actual == "i686" || actual == "i386")
}

/// Evaluate a rule list against an environment.
///
/// An empty list allows the entry. Otherwise the entry starts as denied and
/// the last matching rule decides.
pub fn is_allowed(rules: &[Rule], env: &Environment) -> bool {
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in rules {
        if rule.applies(env) {
            allowed = rule.action == Action::Allow;
        }
    }
    allowed
}

/// Match a Mojang `os.version` regex, limited to the forms Mojang uses:
/// anchors, escaped dots, `\d` and `.*`.
pub fn version_matches(pattern: &str, value: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    let anchored_start = pattern.starts_with('^');
    let body = pattern.strip_prefix('^').unwrap_or(pattern);
    let anchored_end = body.ends_with('$');
    let body = body.strip_suffix('$').unwrap_or(body);

    let tokens = compile(body);
    let text: Vec<char> = value.chars().collect();
    let starts: Vec<usize> = if anchored_start {
        vec![0]
    } else {
        (0..=text.len()).collect()
    };
    starts
        .into_iter()
        .any(|start| match_from(&tokens, &text, start, anchored_end))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Literal(char),
    AnyRun,
    Digit,
    DigitRun,
    AnyChar,
}

fn compile(pattern: &str) -> Vec<Token> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c == '\\' {
            if let Some(next) = chars.get(index + 1) {
                let repeated = chars.get(index + 2) == Some(&'+');
                out.push(match (*next, repeated) {
                    ('d', true) => Token::DigitRun,
                    ('d', false) => Token::Digit,
                    (other, false) => Token::Literal(other),
                    (other, true) => Token::Literal(other),
                });
                index += if repeated { 3 } else { 2 };
                continue;
            }
            index += 1;
            continue;
        }
        if c == '.' && chars.get(index + 1) == Some(&'*') {
            out.push(Token::AnyRun);
            index += 2;
            continue;
        }
        out.push(if c == '.' {
            Token::AnyChar
        } else {
            Token::Literal(c)
        });
        index += 1;
    }
    out
}

fn match_from(tokens: &[Token], text: &[char], index: usize, anchored_end: bool) -> bool {
    let Some((first, rest)) = tokens.split_first() else {
        return !anchored_end || index == text.len();
    };
    match first {
        Token::Literal(c) => {
            index < text.len()
                && text[index] == *c
                && match_from(rest, text, index + 1, anchored_end)
        }
        Token::Digit => {
            index < text.len()
                && text[index].is_ascii_digit()
                && match_from(rest, text, index + 1, anchored_end)
        }
        Token::DigitRun => {
            let mut end = index;
            while end < text.len() && text[end].is_ascii_digit() {
                end += 1;
            }
            (index + 1..=end)
                .rev()
                .any(|next| match_from(rest, text, next, anchored_end))
        }
        Token::AnyChar => index < text.len() && match_from(rest, text, index + 1, anchored_end),
        Token::AnyRun => {
            (index..=text.len()).any(|next| match_from(rest, text, next, anchored_end))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linux() -> Environment {
        Environment::new(
            OsInfo::for_platform("linux", "x86_64", "6.8.0"),
            Features::default(),
        )
    }

    fn windows() -> Environment {
        Environment::new(
            OsInfo::for_platform("windows", "x86_64", "10.0.22631"),
            Features::default(),
        )
    }

    fn rule(action: Action, os: Option<OsRule>, features: Option<BTreeMap<String, bool>>) -> Rule {
        Rule {
            action,
            os,
            features,
        }
    }

    fn os_rule(name: Option<&str>, arch: Option<&str>, version: Option<&str>) -> OsRule {
        OsRule {
            name: name.map(str::to_string),
            arch: arch.map(str::to_string),
            version: version.map(str::to_string),
        }
    }

    #[test]
    fn empty_rules_allow() {
        assert!(is_allowed(&[], &linux()));
    }

    #[test]
    fn allow_rule_for_linux_applies_on_linux_only() {
        let rules = vec![rule(
            Action::Allow,
            Some(os_rule(Some("linux"), None, None)),
            None,
        )];
        assert!(is_allowed(&rules, &linux()));
        assert!(!is_allowed(&rules, &windows()));
    }

    #[test]
    fn windows_only_rule_is_skipped_on_linux() {
        let rules = vec![rule(
            Action::Allow,
            Some(os_rule(Some("windows"), None, None)),
            None,
        )];
        assert!(!is_allowed(&rules, &linux()));
        assert!(is_allowed(&rules, &windows()));
    }

    #[test]
    fn a_later_deny_rule_wins() {
        let rules = vec![
            rule(Action::Allow, None, None),
            rule(
                Action::Deny,
                Some(os_rule(Some("windows"), None, None)),
                None,
            ),
        ];
        assert!(is_allowed(&rules, &linux()));
        assert!(!is_allowed(&rules, &windows()));
    }

    #[test]
    fn arch_and_version_are_checked() {
        let rules = vec![rule(
            Action::Allow,
            Some(os_rule(None, Some("x86"), None)),
            None,
        )];
        assert!(!is_allowed(&rules, &linux()));

        let rules = vec![rule(
            Action::Allow,
            Some(os_rule(None, None, Some("^10\\."))),
            None,
        )];
        assert!(is_allowed(&rules, &windows()));
        assert!(!is_allowed(&rules, &linux()));
    }

    #[test]
    fn version_matching_handles_mojang_patterns() {
        assert!(version_matches("^10\\.", "10.0.22631"));
        assert!(!version_matches("^10\\.", "6.8.0"));
        assert!(version_matches("^10\\.\\d+$", "10.0"));
        assert!(!version_matches("^10\\.\\d+$", "10.0.1"));
        assert!(version_matches(".*", "anything"));
        assert!(version_matches("", "anything"));
    }

    #[test]
    fn features_must_match_exactly() {
        let mut wanted = BTreeMap::new();
        wanted.insert("is_demo_user".to_string(), true);

        let rules = vec![rule(Action::Allow, None, Some(wanted))];
        assert!(!is_allowed(&rules, &linux()));

        let features = Features {
            is_demo_user: true,
            ..Features::default()
        };
        let env = Environment::new(linux().os, features);
        assert!(is_allowed(&rules, &env));

        let mut wanted = BTreeMap::new();
        wanted.insert("has_custom_resolution".to_string(), true);
        let rules = vec![rule(Action::Allow, None, Some(wanted))];
        assert!(!is_allowed(&rules, &linux()));
    }

    #[test]
    fn unknown_features_are_off() {
        let mut wanted = BTreeMap::new();
        wanted.insert("some_future_flag".to_string(), true);
        let rules = vec![rule(Action::Allow, None, Some(wanted))];
        assert!(!is_allowed(&rules, &linux()));
    }

    #[test]
    fn macos_names_osx() {
        let env = Environment::for_platform("osx", "arm64");
        assert_eq!(env.os.name, "osx");
        assert_eq!(env.os.arch, "arm64");
    }

    #[test]
    fn a_rule_without_a_block_matches_everything() {
        let rules = vec![rule(Action::Deny, None, None)];
        assert!(!is_allowed(&rules, &linux()));
        assert!(!is_allowed(&rules, &windows()));
    }
}
