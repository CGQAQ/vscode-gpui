//! How wide the columns of the table are, for those who set it with the
//! keyboard.
use super::table::Column;
use super::*;

pub(in crate::workbench) const RESIZE: &str = "list.resizeColumn";

/// A part of the table for each column that got one.
pub(in crate::workbench) type Widths = [Option<f32>; Column::ALL.len()];

const NO_NUMBER: &str = "Please enter an integer.";
const TOO_FAR: &str = "Please enter a number greater than 0 and less than or equal to 100.";

fn percent(text: &str) -> std::result::Result<f32, &'static str> {
    let number: i64 = text.trim().parse().map_err(|_| NO_NUMBER)?;
    match number {
        1..=100 => Ok(number as f32 / 100.),
        _ => Err(TOO_FAR),
    }
}

fn check(text: &str) -> Option<host::InputValidation> {
    percent(text).err().map(|message| host::InputValidation {
        message: say(message).to_owned(),
        severity: 3,
    })
}

impl Workbench {
    pub(in crate::workbench) fn ask_problem_column(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.problem_view.tree.table {
            return false;
        }
        let named = Column::ALL.into_iter().filter(|c| !c.title().is_empty());
        let columns: Vec<_> = named.collect();
        let items = columns.iter().enumerate();
        let items = items.map(|(handle, column)| host::PickItem {
            handle,
            label: say(column.title()).to_owned(),
            ..Default::default()
        });
        let ask = |placeholder: Option<String>, items, mut input: quick_input::State| {
            let (answer, choice) = async_channel::bounded(1);
            input.answer = Some(answer);
            let picker = Picker::Extension {
                request_id: 0,
                title: None,
                placeholder,
                items,
                checked: None,
                input: Box::new(input),
            };
            (picker, choice)
        };
        let which = say("Select the column to resize, type to filter.").to_owned();
        let list = quick_input::State::new(Default::default());
        let (picker, choice) = ask(Some(which), Some(items.collect()), list);
        self.open_extension_input(picker, Some(String::new()), w, cx);
        cx.spawn_in(w, async move |app, cx| {
            // Escape closes the channel.
            let row = choice.recv().await.ok()?[0].as_u64()? as usize;
            let column = *columns.get(row)?;
            let name = say(column.title());
            let text = format!("Please enter a width in percentage for the '{name}' column.");
            let mut field = quick_input::State::new(host::PickOptions {
                prompt: Some(phrase(&text).into_owned()),
                ..Default::default()
            });
            field.check = Some(Box::new(check));
            let (picker, choice) = ask(None, None, field);
            app.update_here(cx, |app, w, cx| {
                app.open_extension_input(picker, Some(String::new()), w, cx);
            })
            .ok()?;
            let width = percent(choice.recv().await.ok()?.as_str()?).ok()?;
            app.update(cx, |app, cx| {
                app.problem_view.widths[column as usize] = Some(width);
                cx.notify();
            })
            .ok()
        })
        .detach();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_width_is_a_whole_number_up_to_100() {
        assert_eq!(percent("25"), Ok(0.25));
        assert_eq!(percent(" 100 "), Ok(1.));
        for (text, message) in [("", NO_NUMBER), ("2.5", NO_NUMBER), ("0", TOO_FAR)] {
            assert_eq!(percent(text), Err(message));
        }
        assert_eq!(percent("101"), Err(TOO_FAR));
    }
}
