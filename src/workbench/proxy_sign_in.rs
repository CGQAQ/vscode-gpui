//! The question for a sign-in to a proxy. It comes once for each proxy, for
//! the gallery, for new versions and for extensions.
use super::*;
use crate::proxies::{
    Choice,
    sign_in::{self, Answer, KEEPS, Password, Place, Question},
};
use gpui::App;
use source_control::flow::Flow;

const ACCOUNTS: &str = "http.proxyKerberosAllowedProxies";

/// What somebody chose in the dialog.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Account,
    Password { keep: bool },
}

/// The text of the question, and its answers.
fn dialog(question: &Question) -> (String, Vec<(&'static str, Way)>) {
    let wanted = &question.wanted;
    let place = &wanted.place;
    let mut lines = vec![];
    let on = place.on.as_deref().map(crate::remote::place);
    let title = match (wanted.refused, &on) {
        (true, _) => format!("The proxy {place} did not accept the sign-in. Try again?"),
        (false, None) => format!("Sign in to the proxy {place}?"),
        (false, Some(on)) => format!("Sign in to the proxy {place} for extensions on {on}?"),
    };
    lines.push("Without a sign-in it lets nobody into the internet.");
    if wanted.account {
        lines.push(
            "Your account on this computer can prove who you are, without your password. \
             Your settings remember that you agree. Do this only if you trust the proxy.",
        );
    }
    if on.is_some() {
        lines.push("That computer gets your name and password, and shows them to the proxy.");
    } else if wanted.password && !place.secure {
        lines.push("A password goes to this proxy without encryption.");
    }
    let mut ways = vec![];
    if wanted.account {
        ways.push(("Use My Account", Way::Account));
    }
    if wanted.password {
        if KEEPS {
            ways.push(("Sign In and Remember…", Way::Password { keep: true }));
        }
        ways.push(("Sign In…", Way::Password { keep: false }));
    }
    (format!("{title}\n\n{}", lines.join("\n")), ways)
}

/// Both go to the proxy with a colon between them.
fn check(name: &str) -> Option<host::InputValidation> {
    name.contains(':').then(|| host::InputValidation {
        message: "A name can't contain a colon.".into(),
        severity: 3,
    })
}

/// Ask what the requests of the app want to know.
pub(crate) fn watch(cx: &mut App) {
    let questions = sign_in::questions();
    cx.spawn(async move |cx| {
        while let Ok(question) = questions.recv().await {
            let Some((window, app)) = cx.update(|cx| windows::views(cx).pop()) else {
                continue;
            };
            let flow = window.update(cx, |_, w, cx| Flow::beside(app, w.to_async(cx)));
            if let Ok(mut flow) = flow {
                let _ = put(question, &mut flow).await;
            }
        }
    })
    .detach();
}

async fn put(question: Question, flow: &mut Flow) -> source_control::flow::Step {
    let place = question.wanted.place.clone();
    let (text, ways) = dialog(&question);
    let names: Vec<_> = ways.iter().map(|(name, _)| *name).collect();
    let answer = match ways[flow.ask(&text, &names).await?].1 {
        Way::Account => {
            flow.app(|app, _, cx| app.trust_proxy(&place, cx))?;
            Answer::Account
        }
        Way::Password { keep } => {
            let prompt = format!("Proxy {place}. Enter confirms, Escape cancels.");
            let old = question.user.clone();
            let user = flow
                .input_from(&prompt, "Name".into(), old, None, Some(Box::new(check)))
                .await?;
            let password = flow
                .input_secret(Some(prompt), "Password".into(), true)
                .await?;
            Answer::Password {
                password: Password { user, password },
                keep,
            }
        }
    };
    question.answer(answer);
    Ok(())
}

impl Workbench {
    fn trust_proxy(&mut self, place: &Place, cx: &mut Context<Self>) {
        let mut all = self.settings.user[ACCOUNTS].as_array().cloned();
        let all = all.get_or_insert_default();
        all.push(json!(place.address()));
        if let Err(error) = self.write_preference(false, ACCOUNTS, json!(all), cx) {
            self.message("warn", format!("Could not save the choice. {error:#}"), cx);
        }
    }

    /// An extension met a proxy that wants a sign-in. Finding an answer can
    /// take as long as the user needs.
    pub(super) fn answer_proxy(
        &self,
        id: u64,
        cx: &mut Context<Self>,
        find: impl FnOnce(&Choice) -> Value + Send + 'static,
    ) {
        let choice = Choice::new(&self.settings.user);
        let (send, receive) = async_channel::bounded(1);
        std::thread::spawn(move || send.send_blocking(find(&choice)));
        cx.spawn(async move |app, cx| {
            let found = receive.recv().await.unwrap_or_default();
            let _ = app.update(cx, |app, _| app.reply(id, !found.is_null(), found));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxies::sign_in::{Wanted, tests::question};

    fn asked(
        password: bool,
        account: bool,
        secure: bool,
        refused: bool,
    ) -> (String, Vec<&'static str>) {
        let (text, ways) = dialog(&question(Wanted {
            place: Place {
                secure,
                host: "proxy.example".into(),
                port: 8080,
                on: None,
            },
            password,
            account,
            refused,
            after: 0,
        }));
        (text, ways.into_iter().map(|(name, _)| name).collect())
    }

    #[test]
    fn the_question_offers_what_the_proxy_takes() {
        let (text, ways) = asked(true, false, false, false);
        assert!(text.starts_with("Sign in to the proxy proxy.example:8080?\n\n"));
        assert!(text.ends_with("without encryption."));
        assert_eq!(ways.last(), Some(&"Sign In…"));
        assert_eq!(ways.contains(&"Sign In and Remember…"), KEEPS);

        let (text, ways) = asked(false, true, false, false);
        assert!(!text.contains("encryption") && text.contains("Your account"));
        assert_eq!(ways, ["Use My Account"]);

        let (text, ways) = asked(true, true, true, true);
        assert!(text.contains("did not accept") && !text.contains("encryption"));
        assert_eq!(ways[0], "Use My Account");
        assert_eq!(ways.last(), Some(&"Sign In…"));
        assert!(check("me@office").is_none() && check("me:you").is_some());
    }

    #[test]
    fn extensions_on_another_computer_have_a_question_of_their_own() {
        let place = |on: Option<&str>| Place {
            secure: false,
            host: "proxy.example".into(),
            port: 0,
            on: on.map(str::to_owned),
        };
        let (text, _) = dialog(&question(Wanted {
            place: place(Some("ssh-remote+box")),
            password: true,
            account: false,
            refused: false,
            after: 0,
        }));
        let title = "Sign in to the proxy proxy.example for extensions on ssh-remote+box?";
        assert!(text.starts_with(title) && text.contains("That computer gets"));
        assert_ne!(place(None).address(), place(Some("box")).address());
    }
}
