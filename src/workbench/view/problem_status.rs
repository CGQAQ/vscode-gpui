//! The problems in the status bar: how many there are, and the one at the
//! cursor.
use super::*;
use gpui::App;
use parts::{Items, run};

/// Large numbers would push the other items away.
fn packed(count: usize) -> String {
    match count {
        10_000.. => "10K+".to_owned(),
        1_000.. => format!("{}K", count / 1_000),
        _ => count.to_string(),
    }
}

fn tooltip([errors, warnings, infos]: [usize; 3]) -> String {
    let parts = [("Errors", errors), ("Warnings", warnings), ("Infos", infos)];
    let parts = parts.into_iter().filter(|(_, count)| *count > 0);
    let parts: Vec<_> = parts
        .map(|(name, count)| format!("{name}: {count}"))
        .collect();
    match parts.is_empty() {
        true => say("No Problems").to_owned(),
        false => parts.join(", "),
    }
}

impl Workbench {
    /// The most severe problem at the cursor.
    pub(in crate::workbench) fn problem_at_cursor(&self, cx: &App) -> Option<&host::Problem> {
        let tab = self.tabs.get(self.active)?;
        let (path, state) = (tab.path()?, tab.editor()?.read(cx));
        let at = Pos::at(state.text(), state.cursor());
        problems::problem_at(&self.problems, path, at)
    }

    pub(super) fn problem_status(
        &self,
        mut bar: Stateful<Div>,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let color = self.status_palette(cx).status_text;
        let glyph = |name, glyph| icon(self.product_icons.get(name, glyph), 14., color);
        let counts = self.problem_view.rows.all;
        let label = row()
            .gap(px(4.))
            .child(glyph("error", icons::ERROR))
            .child(packed(counts[0]))
            .child(glyph("warning", icons::WARNING))
            .child(packed(counts[1]))
            .when(counts[2] > 0, |s| {
                s.child(glyph("info", icons::INFO)).child(packed(counts[2]))
            });
        let press = run(|app, w, cx| app.problem_command(problems::TOGGLE, w, cx));
        let tip = tooltip(counts);
        bar = bar.child(
            items
                .add("problem-count", label, press, cx)
                .says(tip.clone())
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay()),
        );
        if self.settings.get("problems.visibility", "") == false {
            let label = row().child(glyph("whole-word", icons::drawn('\u{eb7e}')));
            let press = run(|app, w, cx| app.show_settings(Some("@id:problems.visibility"), w, cx));
            bar = bar.child(
                items
                    .add("problem-visibility", label, press, cx)
                    .says("Problems are turned off")
                    .tooltip(|w, cx| {
                        let text = "Problems are turned off. Click to open settings.";
                        Tooltip::new(text).build(w, cx)
                    })
                    .tooltip_show_delay(tip_delay::delay()),
            );
        }
        self.current_problem(bar, items, cx)
    }

    /// The problem at the cursor, if the settings want it in the bar.
    pub(super) fn current_problem(
        &self,
        bar: Stateful<Div>,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if self.settings.get("problems.showCurrentInStatus", "") != true {
            return bar;
        }
        let color = self.status_palette(cx).status_text;
        let glyph = |name, glyph| icon(self.product_icons.get(name, glyph), 14., color);
        let Some(problem) = self.problem_at_cursor(cx) else {
            return bar;
        };
        let (name, shape) = match problem.severity.as_str() {
            "error" => ("error", icons::ERROR),
            "warn" => ("warning", icons::WARNING),
            _ => ("info", icons::INFO),
        };
        let text = problem
            .message
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        let tip = text.clone();
        let label = row()
            .gap(px(4.))
            .min_w_0()
            .max_w(px(500.))
            .child(glyph(name, shape))
            .child(div().min_w_0().truncate().child(text));
        bar.child(
            items
                .add("current-problem", label, None, cx)
                .says(roles::problem_words(problem))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_stay_short_and_leave_out_what_is_missing() {
        let short = [7, 999, 1_000, 9_999, 10_000].map(packed);
        assert_eq!(short, ["7", "999", "1K", "9K", "10K+"]);
        assert_eq!(tooltip([2, 0, 1]), "Errors: 2, Infos: 1");
        assert_eq!(tooltip([0; 3]), "No Problems");
    }
}
