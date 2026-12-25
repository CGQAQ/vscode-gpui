//! Extensions can take their time before a file is saved. After a while the
//! status bar tells so and can cancel the save, and a message offers to save
//! without the rest of their work.
use super::*;

/// These operations have numbers between those of extensions and of clones.
const FIRST: u64 = 1 << 47;
const WORKING: &str = "Running Code Actions and Formatters...";

/// Waits until it is time to tell about a save.
pub(in crate::workbench) struct Slow {
    number: u64,
    text: String,
    _timer: Task<()>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sign {
    /// The entry in the status bar, which cancels the save.
    Bar,
    /// The message, which skips what the extensions do.
    Message,
}

impl Sign {
    fn id(self, number: u64) -> u64 {
        FIRST + number * 2 + (self == Self::Message) as u64
    }

    /// The save that an operation in the status bar or a message stands for.
    fn of(id: u64) -> Option<(u64, Self)> {
        let own = id.checked_sub(FIRST).filter(|own| *own < FIRST)?;
        let sign = [Self::Bar, Self::Message][(own % 2) as usize];
        Some((own / 2, sign))
    }

    /// After how many seconds each of them appears.
    fn times(unsaved: bool) -> [(u64, Self); 2] {
        match unsaved {
            true => [(3, Self::Bar), (5, Self::Message)],
            false => [(3, Self::Message), (5, Self::Bar)],
        }
    }

    fn progress(self, number: u64, title: String) -> host::Progress {
        let (message, place) = match self {
            Self::Bar => (WORKING.to_owned(), host::ProgressPlace::Window),
            Self::Message => (String::new(), host::ProgressPlace::Notification),
        };
        host::Progress {
            id: self.id(number),
            title,
            message,
            cancellable: true,
            percent: None,
            done: false,
            place,
            view: None,
            late: false,
            skips: self == Self::Message,
            source: None,
        }
    }
}

impl Workbench {
    /// Tell about the save of a file if it takes long.
    pub(in crate::workbench) fn watch_save(
        &mut self,
        name: String,
        unsaved: bool,
        cx: &mut Context<Self>,
    ) -> Slow {
        self.saves.next += 1;
        let number = self.saves.next;
        let timer = cx.spawn(async move |this, cx| {
            let mut passed = 0;
            for (seconds, sign) in Sign::times(unsaved) {
                let left = Duration::from_secs(seconds - passed);
                cx.background_executor().timer(left).await;
                passed = seconds;
                let _ = this.update(cx, |app, cx| app.show_slow_save(number, sign, &name, cx));
            }
        });
        Slow {
            number,
            text: WORKING.into(),
            _timer: timer,
        }
    }

    fn show_slow_save(&mut self, number: u64, sign: Sign, name: &str, cx: &mut Context<Self>) {
        let title = match sign {
            Sign::Bar => Some(format!("Saving '{name}'")),
            Sign::Message => self.slow_save(|slow| slow.number == number),
        };
        if let Some(title) = title {
            self.show_progress(sign.progress(number, title), cx);
        }
    }

    /// The text for a save that goes on.
    fn slow_save(&mut self, wanted: impl Fn(&Slow) -> bool) -> Option<String> {
        let files = self
            .saves
            .pending
            .values()
            .filter_map(|job| job.slow.as_ref());
        let others = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Virtual(doc) => doc.slow_save(),
            _ => None,
        });
        let mut all = files.chain(others);
        all.find(|slow| wanted(slow)).map(|slow| slow.text.clone())
    }

    /// The host tells what an extension does for a save right now.
    pub(in crate::workbench) fn save_told(
        &mut self,
        path: &Path,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let slow = match self.saves.pending.get_mut(path) {
            Some(job) => job.slow.as_mut(),
            None => self.tabs.iter_mut().find_map(|tab| match tab {
                Tab::Virtual(doc) if Path::new(&doc.uri) == path => doc.slow_save_mut(),
                _ => None,
            }),
        };
        let Some(slow) = slow else { return };
        slow.text.clone_from(&text);
        let number = slow.number;
        if self.progress.contains_key(&Sign::Message.id(number)) {
            self.show_progress(Sign::Message.progress(number, text), cx);
        }
    }

    /// The save has ended, one way or the other.
    pub(in crate::workbench) fn forget_slow(&mut self, slow: impl Into<Option<Slow>>) {
        let Some(slow) = slow.into() else { return };
        for sign in [Sign::Bar, Sign::Message] {
            self.forget_progress(sign.id(slow.number));
        }
    }

    /// The button beside something that takes a while.
    pub(in crate::workbench) fn stop_progress(
        &mut self,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((number, sign)) = Sign::of(id) else {
            return self.cancel_progress(id);
        };
        let skips = sign == Sign::Message;
        let mut jobs = self.saves.pending.iter();
        let path =
            jobs.find(|(_, job)| job.slow.as_ref().is_some_and(|slow| slow.number == number));
        if let Some(path) = path.map(|(path, _)| path.clone()) {
            match skips {
                true => self.skip_save(&path, false, w, cx),
                false => self.cancel_save(&path),
            }
        } else {
            let ix = self.tabs.iter().position(|tab| {
                let slow = match tab {
                    Tab::Virtual(doc) => doc.slow_save(),
                    _ => None,
                };
                slow.is_some_and(|slow| slow.number == number)
            });
            if let Some(ix) = ix {
                self.end_provider_wait(ix, skips);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_belongs_to_one_save() {
        for number in [1, 2, 900] {
            for sign in [Sign::Bar, Sign::Message] {
                assert_eq!(Sign::of(sign.id(number)), Some((number, sign)));
            }
        }
        // Those of extensions, of clones and of the host itself.
        assert_eq!(Sign::of(3), None);
        assert_eq!(Sign::of((1 << 48) + 1), None);
        assert_eq!(Sign::of((1 << 53) - 1), None);
    }

    #[test]
    fn unsaved_text_can_be_cancelled_before_it_can_skip() {
        assert_eq!(Sign::times(true), [(3, Sign::Bar), (5, Sign::Message)]);
        assert_eq!(Sign::times(false), [(3, Sign::Message), (5, Sign::Bar)]);
    }
}
