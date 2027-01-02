//! Nebula's own page for passwords and for questions that matter. Discord's page and the plugins
//! in it are not trusted with either, so all they can do is ask for this page to be opened.

use std::{
    collections::VecDeque,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use crate::{
    accounts::{Entry, Secret},
    backup::{Backup, MIN_PASSWORD_CHARS},
    prefs, themes, userdata,
};

/// What the page was opened for.
pub enum Task {
    AddAccount,
    RemoveAccount(Entry),
    SwitchAccount(Entry),
    Export,
    /// The chosen file, which has accounts that need its password.
    Import(Arc<Backup>),
    RestartSetup,
    Wipe,
}

impl Task {
    fn mode(&self) -> &'static str {
        match self {
            Self::AddAccount => "add",
            Self::RemoveAccount(_) => "remove",
            Self::SwitchAccount(_) => "switch",
            Self::Export => "export",
            Self::Import(_) => "import",
            Self::RestartSetup => "setup",
            Self::Wipe => "wipe",
        }
    }

    fn account(&self) -> Option<&Entry> {
        match self {
            Self::RemoveAccount(account) | Self::SwitchAccount(account) => Some(account),
            _ => None,
        }
    }
}

/// What the user did in the page.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Ready,
    Cancel,
    Yes,
    /// Export or import without the accounts.
    WithoutAccounts,
    Password(Secret),
    Account {
        name: String,
        email: String,
        password: Secret,
    },
    /// Close Nebula, once the command that removes it was shown.
    Quit,
}

impl Answer {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "form:ready" => Self::Ready,
            "form:cancel" => Self::Cancel,
            "form:yes" => Self::Yes,
            "form:without-accounts" => Self::WithoutAccounts,
            "form:quit" => Self::Quit,
            _ => {
                if let Some(password) = text.strip_prefix("form:password:") {
                    return (!password.is_empty())
                        .then(|| Self::Password(Secret::new(password.to_owned())));
                }
                let account = text.strip_prefix("form:account:")?;
                let mut account: Value = serde_json::from_str(account).ok()?;
                let Value::String(password) = account.get_mut("password")?.take() else {
                    return None;
                };
                let password = Secret::new(password);
                Self::Account {
                    name: account.get("name")?.as_str()?.to_owned(),
                    email: account.get("email")?.as_str()?.to_owned(),
                    password,
                }
            }
        })
    }
}

/// Whether a password may lock the accounts in an export.
pub fn is_export_password(password: &str) -> bool {
    password.chars().count() >= MIN_PASSWORD_CHARS
}

/// What the page starts with.
pub fn page_config(data_dir: &Path, task: &Task) -> Value {
    userdata::read_once(data_dir, || {
        let (background, accent) = themes::colors(data_dir);
        let account = task
            .account()
            .map(|account| json!({ "name": account.name, "email": account.email }));
        json!({
            "mode": task.mode(),
            "account": account,
            "min": MIN_PASSWORD_CHARS,
            "bg": background,
            "accent": accent,
            "cursor": prefs::cursor(data_dir),
            "cursorPicture": prefs::cursor_picture(data_dir),
            "isStill": prefs::performance(data_dir),
        })
    })
}

/// Lets something happen `most` times `within` a while, so a script in a loop cannot keep
/// Nebula busy.
pub struct Limit {
    times: VecDeque<Instant>,
    most: usize,
    within: Duration,
}

impl Limit {
    pub fn new(most: usize, within: Duration) -> Self {
        Self {
            times: VecDeque::new(),
            most,
            within,
        }
    }

    pub fn allows(&mut self, now: Instant) -> bool {
        while self
            .times
            .front()
            .is_some_and(|time| now.duration_since(*time) >= self.within)
        {
            self.times.pop_front();
        }
        let is_allowed = self.times.len() < self.most;
        if is_allowed {
            self.times.push_back(now);
        }
        is_allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_exactly() {
        assert_eq!(Answer::parse("form:yes"), Some(Answer::Yes));
        assert_eq!(
            Answer::parse("form:password: a:b "),
            Some(Answer::Password(Secret::new(" a:b ".into())))
        );
        assert_eq!(
            Answer::parse(r#"form:account:{"name":"x","email":"a@b.c","password":"p:w"}"#),
            Some(Answer::Account {
                name: "x".into(),
                email: "a@b.c".into(),
                password: Secret::new("p:w".into()),
            })
        );
        for text in [
            "form:password:",
            "form:account:{}",
            r#"form:account:{"name":"x","email":"a@b.c","password":1}"#,
            "form:Yes",
            "yes",
            "",
        ] {
            assert_eq!(Answer::parse(text), None, "{text}");
        }
    }

    #[test]
    fn answers_are_not_page_messages() {
        for text in ["form:yes", "form:quit", "form:password:x", "form:account:x"] {
            assert_eq!(crate::message::PageMessage::parse(text), None, "{text}");
        }
    }

    #[test]
    fn passwords_are_not_printed() {
        let answer = Answer::parse("form:password:hunter2").unwrap();
        assert!(!format!("{answer:?}").contains("hunter2"));
    }

    #[test]
    fn short_export_passwords_are_refused() {
        assert!(!is_export_password("1234567"));
        assert!(is_export_password("12345678"));
        // Counted as the page counts them.
        assert!(!is_export_password("🌙🌙🌙🌙"));
    }

    #[test]
    fn the_page_knows_every_mode() {
        let page = include_str!("form.html");
        let account = Entry {
            id: "1".into(),
            name: "Main".into(),
            email: "a@b.c".into(),
        };
        let dir = userdata::Scratch::new("form");
        for task in [
            Task::AddAccount,
            Task::RemoveAccount(account.clone()),
            Task::SwitchAccount(account),
            Task::Export,
            Task::RestartSetup,
            Task::Wipe,
        ] {
            let config = page_config(&dir, &task);
            let mode = config["mode"].as_str().unwrap();
            assert!(page.contains(&format!("    {mode}: {{")), "{mode}");
            assert_eq!(config["account"].is_null(), task.account().is_none());
        }
        assert!(page.contains("    import: {"));
    }

    #[test]
    fn a_limit_lets_only_so_many_through() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut limit = Limit::new(2, Duration::from_secs(10));
        assert!(limit.allows(at(0)) && limit.allows(at(1)));
        assert!(!limit.allows(at(9)));
        assert!(limit.allows(at(10)));
        assert!(!limit.allows(at(10)));
        assert!(limit.allows(at(11)));
    }
}
