//! What debuggers ask about terminals. Their programs run in ordinary shells,
//! which VS Code's own code opens and reuses. Only a terminal outside of the
//! app starts here.
use super::{
    file_commands::{external, start_outside},
    *,
};
use crate::host::terminals::Outside;

impl Workbench {
    /// The debugger gets no process ID, as that terminal does not tell it.
    pub(in crate::workbench) fn debug_outside(
        &mut self,
        id: u64,
        run: &Outside,
        cx: &mut Context<Self>,
    ) {
        if self.authority().is_some() || !self.require_trust(cx) {
            return self.reply(id, false, Value::Null);
        }
        match self.start_debugged_outside(run, cx) {
            Ok(()) => self.reply(id, true, Value::Null),
            Err(problem) => self.reply(id, false, json!(problem)),
        }
    }

    fn start_debugged_outside(
        &mut self,
        run: &Outside,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let shell = self.outside();
        let (program, args) = run.args.split_first().ok_or("No program is named.")?;
        let home = std::env::home_dir().unwrap_or_default();
        let folder = Some(&run.cwd).filter(|folder| !folder.as_os_str().is_empty());
        let run = external::Run {
            program: Path::new(program),
            args,
            folder: folder.unwrap_or(&home),
            env: &run.env,
        };
        let command = shell.run(&run);
        let command =
            command.map_err(|error| format!("Could not start {}. {error}", shell.program))?;
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            self.explorer.shown.push(program.into());
            return Ok(());
        }
        start_outside(&shell, command, cx)
    }

    /// Whether a shell runs a program, so that a debugger needs another one.
    pub(in crate::workbench) fn tell_whether_busy(
        &self,
        id: u64,
        pid: u32,
        cx: &mut Context<Self>,
    ) {
        let look = cx.background_spawn(async move { crate::terminal::runs_something(pid, &[]) });
        cx.spawn(async move |app, cx| {
            let busy = look.await;
            let _ = app.update(cx, |app, _| app.reply(id, true, json!(busy)));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_of_a_program_gets_into_a_log() {
        let run: Outside = serde_json::from_value(json!({
            "args": ["tool", "--password=a1b2"], "cwd": "/work", "env": {"SECRET": "c3d4", "GONE": null}
        }))
        .unwrap();
        assert_eq!(run.env["GONE"], None);
        assert_eq!(format!("{run:?}"), "Outside { .. }");
    }
}
