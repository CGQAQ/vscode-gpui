//! `view ` goes to a view, a terminal or an output, `term ` to a terminal.
use super::*;
use explorer::sections::Section;
use view_locations::{Builtin, Side};

pub const OPEN: &str = "workbench.action.openView";
pub const QUICK: &str = "workbench.action.quickOpenView";
pub const TERMINALS: &str = "workbench.action.quickOpenTerm";

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Side(Builtin),
    Section(Section),
    Files,
    Stack(String),
    Extension(String),
    Bottom(Bottom),
    Terminal(terminals::Id),
    NewTerminal(&'static str),
    Console(String),
    Output(Option<String>),
}

pub struct View {
    title: String,
    group: SharedString,
    target: Target,
}

fn view(title: impl Into<String>, group: impl Into<SharedString>, target: Target) -> View {
    View {
        title: title.into(),
        group: group.into(),
        target,
    }
}

/// Views that match the text, or whose group does.
fn matching<'a>(typed: &str, views: &'a [View]) -> Vec<(&'a View, Marks)> {
    let typed = typed.trim();
    let found = |view: &'a View| match marks(&view.title, typed) {
        Some(marks) => Some((view, marks)),
        None => marks(&view.group, typed).map(|_| (view, vec![])),
    };
    views.iter().filter_map(found).collect()
}

impl Workbench {
    pub(super) fn view_targets(&self) -> Vec<View> {
        let mut views = vec![];
        let layout = &self.view_locations;
        let secondary: Vec<_> = layout.secondary_builtins().collect();
        let mut inside = vec![];
        for (group, side) in ["Side Bar", "Secondary Side Bar", "Panel"]
            .into_iter()
            .zip(Side::ALL)
        {
            for kind in Builtin::ALL {
                if side != Side::Panel && secondary.contains(&kind) == (side == Side::Secondary) {
                    views.push(view(kind.title(), group, Target::Side(kind)));
                }
            }
            if side == Side::Panel {
                for (title, bottom) in [
                    ("Problems", Bottom::Problems),
                    ("Output", Bottom::Output),
                    ("Debug Console", Bottom::Debug),
                    ("Terminal", Bottom::Terminal),
                    ("Comments", Bottom::Comments),
                    ("Tasks", Bottom::Tasks),
                    ("Test Results", Bottom::TestResults),
                ] {
                    views.push(view(title, group, Target::Bottom(bottom)));
                }
                if self.refactoring() {
                    let target = Target::Bottom(Bottom::RefactorPreview);
                    views.push(view("Refactor Preview", group, target));
                }
            }
            for stack in layout.stacks(side) {
                let name = self.stack_name(&stack);
                let title = name.clone().unwrap_or_else(|| self.stack_heading(&stack));
                views.push(view(title, group, Target::Stack(stack.id)));
                let Some(name) = name else { continue };
                inside.extend(
                    (stack.views.into_iter())
                        .map(|id| view(self.view_title(&id), name.clone(), Target::Extension(id))),
                );
            }
        }
        views.push(view("Folders", "Explorer", Target::Files));
        for section in Section::ALL {
            views.push(view(section.title(), "Explorer", Target::Section(section)));
        }
        for kind in Builtin::ALL {
            for id in layout.guests(kind).views {
                views.push(view(
                    self.view_title(&id),
                    kind.title(),
                    Target::Extension(id),
                ));
            }
        }
        views.extend(inside);
        for (id, title) in self.terminal_names() {
            views.push(view(title, "Terminal", Target::Terminal(id)));
        }
        for (id, title) in self.repl.console_names() {
            views.push(view(title, "Debug Console", Target::Console(id)));
        }
        views.push(view("Code GPUI", "Output", Target::Output(None)));
        for (id, channel) in self.channels.items.iter().filter(|(_, c)| !c.hidden) {
            let target = Target::Output(Some(id.clone()));
            views.push(view(&channel.label, "Output", target));
        }
        views
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn view_names(&self, group: &str) -> String {
        let views = self.view_targets().into_iter();
        let names = views.filter(|view| view.group.as_ref() == group);
        names.map(|view| view.title).collect::<Vec<_>>().join(", ")
    }

    pub(super) fn terminal_targets(&self) -> Vec<View> {
        let names = self.terminal_names().into_iter();
        let mut views: Vec<_> = names
            .map(|(id, title)| view(title, "", Target::Terminal(id)))
            .collect();
        for (title, command) in [
            ("Create New Terminal", "terminalNew"),
            ("Create New Terminal With Profile…", "terminalProfile"),
        ] {
            views.push(view(title, " ", Target::NewTerminal(command)));
        }
        views
    }

    pub(super) fn list_views(&mut self, text: &str, cx: &mut Context<Self>) {
        let views = match &self.picker {
            Some(Picker::Views(views) | Picker::Terminals(views)) => views,
            _ => return,
        };
        let mut list = List::default();
        let mut group = SharedString::default();
        for (view, marks) in matching(self.quick_term(text), views) {
            list.add(Row::View(view.target.clone()), &view.title, "");
            let choice = list.last();
            choice.marks = marks;
            if group != view.group {
                group = view.group.clone();
                choice.group = Some(group.trim().to_owned().into());
            }
        }
        self.show_rows(list, cx);
    }

    pub(super) fn open_view_target(
        &mut self,
        target: Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Target::Side(kind) => self.show_side(kind.sidebar(), w, cx),
            Target::Files => {
                self.show_side(Sidebar::Explorer, w, cx);
                w.focus(&self.explorer.focus, cx);
            }
            Target::Section(section) => self.open_section(section, w, cx),
            Target::Stack(id) => self.show_stack(&id, w, cx),
            Target::Extension(id) => self.present_view(&id, false, w, cx),
            Target::Bottom(bottom) => self.show_bottom(bottom, w, cx),
            Target::Terminal(id) => self.go_to_terminal(id, w, cx),
            Target::NewTerminal(command) => self.command(&Cmd(command), w, cx),
            Target::Console(id) => self.choose_debug_console(&id, w, cx),
            Target::Output(id) => self.choose_output(id, false, w, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_brings_its_views() {
        let views = [
            view("Search", "Side Bar", Target::Side(Builtin::Search)),
            view("Outline", "Explorer", Target::Section(Section::Outline)),
            view("Timeline", "Explorer", Target::Section(Section::Timeline)),
        ];
        let titles = |typed| {
            let found = matching(typed, &views);
            found
                .iter()
                .map(|(v, _)| v.title.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(""), ["Search", "Outline", "Timeline"]);
        assert_eq!(titles("line"), ["Outline", "Timeline"]);
        assert_eq!(titles("explorer"), ["Outline", "Timeline"]);
        assert_eq!(titles("side"), ["Search"]);
        assert_eq!(titles("qq"), [""; 0]);
    }
}
