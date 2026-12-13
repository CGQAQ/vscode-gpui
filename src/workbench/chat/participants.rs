//! Resolve an explicit recipient before handing any text to an extension.
//! Invalid @mentions and slash commands must never fall through to a model.
use super::*;
use host::chat::{Followup, Participant};

pub(in crate::workbench) struct Suggestion {
    pub label: String,
    pub detail: String,
    pub value: String,
}

pub(super) struct Message {
    pub participant: Option<String>,
    pub command: Option<String>,
    pub body: String,
    pub display: String,
    pub label: String,
}

fn mention<'a>(participants: &[Participant], target: &'a Participant) -> &'a str {
    if participants
        .iter()
        .any(|p| p.id != target.id && p.name.eq_ignore_ascii_case(&target.name))
    {
        &target.id
    } else {
        &target.name
    }
}

fn participant<'a>(
    participants: &'a [Participant],
    name: &str,
) -> Result<&'a Participant, &'static str> {
    let mut hits = participants
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case(name) || p.id.eq_ignore_ascii_case(name));
    let first = hits
        .next()
        .ok_or("Unknown chat participant. Choose a participant with @.")?;
    if hits.next().is_some() {
        return Err("More than one participant has this name. Choose the full ID from the @ menu.");
    }
    Ok(first)
}

fn split(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace)
        .map(|(name, rest)| (name, rest.trim_start()))
        .unwrap_or((text, ""))
}

fn addressed(
    p: &Participant,
    command: Option<&str>,
    body: &str,
    display: &str,
) -> Result<Message, &'static str> {
    let command = if let Some(name) = command {
        let Some(command) = p
            .commands
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
        else {
            return Err(
                "Unknown chat command. Type / after the participant name to see available commands.",
            );
        };
        Some(command.name.clone())
    } else {
        None
    };
    if command.is_none() && body.trim().is_empty() {
        return Err("Add a message after the participant name.");
    }
    Ok(Message {
        participant: Some(p.id.clone()),
        command,
        body: body.to_owned(),
        display: display.to_owned(),
        label: p.full_name.clone(),
    })
}

pub(super) fn parse(
    participants: &[Participant],
    text: &str,
    model: &str,
) -> Result<Message, &'static str> {
    let Some(address) = text.trim_start().strip_prefix('@') else {
        return Ok(Message {
            participant: None,
            command: None,
            body: text.to_owned(),
            display: text.to_owned(),
            label: model.to_owned(),
        });
    };
    let (name, body) = split(address);
    let p = participant(participants, name)?;
    if let Some(cmd) = body.strip_prefix('/') {
        let (cmd, body) = split(cmd);
        return addressed(p, Some(cmd), body, text);
    }
    addressed(p, None, body, text)
}

fn followup(participants: &[Participant], item: &Followup) -> Result<Message, &'static str> {
    let p = participants
        .iter()
        .find(|p| p.id == item.participant)
        .ok_or("This chat participant is no longer available.")?;
    let command = item
        .command
        .as_ref()
        .map(|s| format!(" /{s}"))
        .unwrap_or_default();
    let display = format!("@{}{command} {}", mention(participants, p), item.prompt);
    addressed(p, item.command.as_deref(), &item.prompt, &display)
}

fn suggestions(participants: &[Participant], text: &str, manual: bool) -> Vec<Suggestion> {
    let address = text.trim_start().strip_prefix('@');
    let (prefix, rest) = address.map(split).unwrap_or_default();
    if !manual {
        let Some(raw) = address else {
            return vec![];
        };
        if raw.contains(char::is_whitespace) {
            if let Ok(p) = participant(participants, prefix)
                && let Some(query) = rest.strip_prefix('/')
                && !query.contains(char::is_whitespace)
            {
                return p
                    .commands
                    .iter()
                    .filter(|c| {
                        c.name
                            .to_ascii_lowercase()
                            .starts_with(&query.to_ascii_lowercase())
                    })
                    .map(|c| Suggestion {
                        label: format!("/{}", c.name),
                        detail: c.description.clone(),
                        value: format!("@{} /{} ", mention(participants, p), c.name),
                    })
                    .collect();
            }
            return vec![];
        }
    }
    let body = if manual && address.is_none() {
        text
    } else {
        rest
    };
    let query = prefix.to_ascii_lowercase();
    participants
        .iter()
        .filter(|p| {
            manual
                || p.name.to_ascii_lowercase().contains(&query)
                || p.id.to_ascii_lowercase().contains(&query)
        })
        .map(|p| Suggestion {
            label: format!("@{} · {}", mention(participants, p), p.full_name),
            detail: format!("{} · {}", p.extension_id, p.description),
            value: format!("@{} {body}", mention(participants, p)),
        })
        .collect()
}

impl Chat {
    pub(in crate::workbench) fn recipient(&self, cx: &gpui::App) -> Option<&Participant> {
        let input = self.input.read(cx).value();
        let (name, _) = split(input.trim_start().strip_prefix('@')?);
        participant(&self.participants, name).ok()
    }

    pub(in crate::workbench) fn participants_changed(
        &mut self,
        participants: Vec<Participant>,
        cx: &gpui::App,
    ) {
        self.participants = participants;
        if self.menu == Some(Menu::Suggestions) {
            self.suggest(false, cx);
        }
    }

    pub(super) fn suggest(&mut self, manual: bool, cx: &gpui::App) {
        let input = self.input.read(cx);
        self.suggestions = if input.is_composing() {
            vec![]
        } else {
            let text = input.value();
            let mut candidates = suggestions(&self.participants, &text, manual);
            if candidates.is_empty() && !manual && self.recipient(cx).is_some() {
                candidates = tools::completions(&self.tools, &text);
            }
            candidates
        };
        self.menu = (!self.suggestions.is_empty()).then_some(Menu::Suggestions);
        if self.menu.is_some() {
            self.cursor = 0;
            self.menu_scroll.scroll_to_item(0);
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn chat_mentions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.chat.menu == Some(Menu::Suggestions) {
            self.chat.menu = None;
        } else {
            self.chat.suggest(true, cx);
        }
        w.focus(&self.chat.input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(in crate::workbench) fn chat_vote(
        &mut self,
        id: u64,
        helpful: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(turn) = self.chat.current.turns.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if turn.vote == Some(helpful) {
            return;
        }
        turn.vote = Some(helpful);
        self.send(json!({"type":"chat","op":"vote","session":self.chat.current.id,"id":id,"helpful":helpful}));
        cx.notify();
    }

    pub(in crate::workbench) fn chat_followup(
        &mut self,
        id: u64,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chat.model().is_none() || !self.require_trust(cx) {
            return;
        }
        let Some(item) = self
            .chat
            .current
            .turns
            .back()
            .filter(|t| t.id == id && !t.running)
            .and_then(|t| t.followups.get(index))
        else {
            return;
        };
        match followup(&self.chat.participants, item) {
            Ok(message) => self.send_chat_message(message, false, w, cx),
            Err(error) => self.message("warn", error, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(id: &str) -> Participant {
        Participant {
            id: id.into(),
            name: "stats".into(),
            full_name: "Text Stats".into(),
            description: String::new(),
            extension_id: "publisher.example".into(),
            commands: vec![host::chat::Command {
                name: "top".into(),
                description: "Most frequent".into(),
            }],
        }
    }

    #[test]
    fn routes_explicit_mentions_and_slashes_and_preserves_prompt_text() {
        let recipients = [sample("publisher.stats")];
        let message = parse(&recipients, " @STATS /top   hi 👋\nthere", "model").unwrap();
        assert_eq!(message.participant.as_deref(), Some("publisher.stats"));
        assert_eq!(message.command.as_deref(), Some("top"));
        assert_eq!(message.body, "hi 👋\nthere");
        assert_eq!(
            parse(&recipients, "  me@example.org or @stats", "model")
                .unwrap()
                .body,
            "  me@example.org or @stats"
        );
        assert!(parse(&recipients, "@gone test", "model").is_err());
        assert!(parse(&recipients, "@stats /unknown private", "model").is_err());
        assert!(parse(&recipients, "@stats", "model").is_err());
        assert_eq!(
            suggestions(&recipients, "@stats /t", false)[0].value,
            "@stats /top "
        );
        assert!(suggestions(&recipients, "@stats /top ", false).is_empty());
        assert_eq!(
            suggestions(&recipients, "my draft", true)[0].value,
            "@stats my draft"
        );
    }

    #[test]
    fn ambiguous_mentions_require_explicit_id_and_followups_keep_their_target() {
        let recipients = [sample("one.stats"), sample("two.stats")];
        assert!(parse(&recipients, "@stats hi", "model").is_err());
        assert_eq!(
            suggestions(&recipients, "@sta", false)[1].value,
            "@two.stats "
        );
        assert_eq!(
            parse(&recipients, "@two.stats hi", "model")
                .unwrap()
                .participant
                .as_deref(),
            Some("two.stats")
        );
        let item = Followup {
            participant: "one.stats".into(),
            title: "Test".into(),
            prompt: "@other private".into(),
            command: None,
        };
        let msg = followup(&recipients, &item).unwrap();
        assert_eq!(msg.participant.as_deref(), Some("one.stats"));
        assert_eq!(msg.body, "@other private");
        assert!(followup(&recipients[1..], &item).is_err());
    }
}
