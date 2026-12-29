use super::*;
use settings::{
    Action::Member,
    collection::{Collection, Command, PAGE},
};

pub(super) fn render(
    app: &Workbench,
    mut content: Stateful<Div>,
    page: &Page,
    item: &Preference,
    list: &Collection,
    cx: &mut Context<Workbench>,
) -> Div {
    let p = theme::palette(cx);
    let schema = item.collection.as_ref().unwrap();
    let mut footer = row().gap(px(6.)).flex_wrap();
    if let Some(field) = &list.field {
        content = content.child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(field.title.clone()),
        );
        let spec = &field.schema;
        if !spec.help.is_empty() {
            content = content.child(spec.help.clone());
        }
        if list.typing() {
            let mut hint = if field.key_input() {
                "Enter a new property name".into()
            } else {
                match spec.kind.as_str() {
                    "integer" => "Whole number",
                    "number" => "Number",
                    _ => say("Text"),
                }
                .to_string()
            };
            for (name, bound) in [
                ("minimum", spec.minimum),
                ("maximum", spec.maximum),
                ("minimum length", spec.min_length),
                ("maximum length", spec.max_length),
            ] {
                if let Some(n) = bound {
                    hint.push_str(&format!("    ·    {name} {n}"));
                }
            }
            content = content
                .child(div().text_color(rgb(p.dim)).child(hint))
                .child(Input::new(&page.input).field(p).cleanable(true));
        } else {
            let mut choices = row().gap(px(6.)).flex_wrap();
            for i in 0..spec.choices.len() {
                choices = choices.child(button(
                    "entry-choice",
                    i,
                    option(spec, i),
                    Member(Command::Choice(i)),
                    i == field.choice,
                    cx,
                ));
            }
            content = content.child(choices);
            if let Some(note) = spec.descriptions.get(field.choice) {
                content = content.child(note.clone());
            }
        }
        footer = footer
            .child(button(
                "entry-apply",
                0,
                say(if field.key_input() { "Next" } else { "Apply" }),
                Member(Command::Apply),
                true,
                cx,
            ))
            .child(button(
                "entry-cancel",
                0,
                say("Back"),
                Member(Command::Back),
                false,
                cx,
            ))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(p.dim))
                    .child("Enter applies    ·    Esc goes back"),
            );
    } else {
        let (rows, hidden) = list.rows(item);
        let first = list.selected / PAGE * PAGE;
        let array = item.kind == "array";
        let mut hint = if array {
            format!(
                "Saving replaces the list at this scope. Reset inherits the list from {}.",
                list.list_source().unwrap_or("defaults")
            )
        } else {
            "Only local overrides are saved. Removing an override restores its inherited value."
                .into()
        };
        if page.language.starts_with('[') {
            hint.push_str(" Single-language overrides take priority.");
        }
        content = content.child(div().text_color(rgb(p.dim)).child(hint));
        let mut actions = row().gap(px(6.));
        if schema.entry.is_some() {
            actions = actions.child(button(
                "entry-add",
                0,
                say(if array { "Add Item" } else { "Add Property" }),
                Member(Command::Add),
                false,
                cx,
            ));
        }
        if rows.len() > PAGE {
            actions = actions.child(spacer());
            if first > 0 {
                actions = actions.child(button(
                    "entry-back",
                    0,
                    say("Previous"),
                    Member(Command::Select(first - PAGE)),
                    false,
                    cx,
                ));
            }
            actions = actions.child(format!(
                "{}–{} of {}",
                first + 1,
                (first + PAGE).min(rows.len()),
                rows.len()
            ));
            if first + PAGE < rows.len() {
                actions = actions.child(button(
                    "entry-next",
                    0,
                    say("Next"),
                    Member(Command::Select(first + PAGE)),
                    false,
                    cx,
                ));
            }
        } else {
            actions = actions.child(format!("{} entries", rows.len()));
        }
        content = content.child(actions);
        for (i, entry) in rows.iter().enumerate().skip(first).take(PAGE) {
            let value = match &entry.value {
                Some(Value::String(text)) => format!("{text:?}"),
                Some(v) => label(v),
                None => say("Not set").into(),
            };
            let mut name = entry.name.clone();
            if schema.required.contains(&name) {
                name.push_str(" (required)");
            }
            let mut line = row()
                .id(("entry", i))
                .named(Role::ListItem, roles::words([&name, &value]))
                .aria_selected(list.selected == i)
                .gap(px(6.))
                .min_w_0()
                .px(px(6.))
                .py(px(4.))
                .cursor_pointer()
                .when(list.selected == i, |r| r.bg(rgb(p.line)))
                .hover(move |s| s.hovered(p))
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    let command = if event.click_count() > 1 {
                        Command::Edit(i)
                    } else {
                        Command::Select(i)
                    };
                    app.preference_action(Member(command), w, cx);
                }))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(div().flex_1().min_w_0().truncate().child(value.clone()));
            if array {
                line = list_drag::entry(line, &item.key, i, value, cx)
                    .relative()
                    .children(app.noted(format!("entry-{i}")));
            } else {
                line = line.child(
                    div()
                        .text_color(rgb(p.dim))
                        .text_size(px(11.))
                        .truncate()
                        .child(entry.source.clone()),
                );
            }
            line = line.child(button(
                "entry-edit",
                i,
                say("Edit"),
                Member(Command::Edit(i)),
                false,
                cx,
            ));
            if entry.local {
                line = line.child(button(
                    "entry-remove",
                    i,
                    say("Remove"),
                    Member(Command::Remove(i)),
                    false,
                    cx,
                ));
            }
            content = content.child(line);
        }
        if hidden > 0 {
            content = content.child(div().text_color(rgb(p.dim)).child(format!(
                "{hidden} unlisted properties will be preserved. Use Open Settings (JSON) for advanced values."
            )));
        }
        content = content.child(div().text_size(px(11.)).text_color(rgb(p.dim)).child(
            if schema.entry.is_some() {
                "↑ ↓ select    ·    Enter edits    ·    A adds    ·    Delete removes"
            } else {
                "↑ ↓ select    ·    Enter edits    ·    Delete removes"
            },
        ));
        footer = footer
            .child(button(
                "save-pref",
                0,
                say("Save"),
                Action::Confirm,
                true,
                cx,
            ))
            .child(button(
                "cancel-pref",
                0,
                say("Cancel"),
                Action::Cancel,
                false,
                cx,
            ))
            .child(button(
                "open-pref",
                0,
                say("Open Settings (JSON)"),
                Action::Json,
                false,
                cx,
            ))
            .child(div().text_size(px(11.)).text_color(rgb(p.dim)).child(
                if cfg!(target_os = "macos") {
                    "⌘ Enter saves    ·    Esc cancels"
                } else {
                    "Ctrl Enter saves    ·    Esc cancels"
                },
            ));
    }
    col()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .gap(px(9.))
        .child(content)
        .child(footer)
}
