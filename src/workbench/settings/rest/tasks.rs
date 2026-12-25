//! The settings for tasks.
use super::*;

pub(super) fn rows() -> Vec<Preference> {
    vec![
        choice(
            "task.autoDetect",
            "Task · Auto Detect",
            "Ask all extensions for their tasks. The list of tasks can come faster without that. Tasks of extensions that stand in `tasks.json` always work.",
            &[
                (json!("on"), "Extensions offer their tasks"),
                (json!("off"), "Only the tasks of `tasks.json`"),
            ],
        ),
        choice(
            "task.saveBeforeRun",
            "Task · Save Before Run",
            "Save the files with unsaved changes before a task runs. Files without a name are left out.",
            &[
                (json!("always"), "Always save them"),
                (json!("never"), "Never save them"),
                (json!("prompt"), "Ask whether to save them"),
            ],
        ),
        file(
            "task.problemMatchers.neverPrompt",
            "Task · Problem Matchers: Never Prompt",
            "Run a task without the question how to find problems in its output. `true` is for all tasks. An object names the kinds of tasks: `{ \"shell\": true }`.",
            json!(false),
        ),
        switch(
            "task.quickOpen.detail",
            "Task · Quick Open: Detail",
            "Show the `detail` of a task as a second line in lists of tasks.",
            true,
        ),
        number(
            "task.quickOpen.history",
            "Task · Quick Open: History",
            "How many of the tasks that ran last are at the top of the list of tasks. With `0` there are none.",
            30,
            (0., 30.),
        ),
        switch(
            "task.quickOpen.skip",
            "Task · Quick Open: Skip",
            "Run a task without the list if there is only one to choose.",
            false,
        ),
        switch(
            "task.quickOpen.showAll",
            "Task · Quick Open: Show All",
            "Show all tasks at once in **Tasks: Run Task**. This can take longer than the list that has one row for each kind of task of the extensions.",
            false,
        ),
        number(
            "task.notifyWindowOnTaskCompletion",
            "Task · Notify Window On Task Completion",
            "Show a notification of the system when a task ends that ran for at least this many milliseconds, while you use another program. `0` is for every task, `-1` for none.",
            60_000,
            (-1., f64::from(i32::MAX)),
        ),
        switch(
            "task.verboseLogging",
            "Task · Verbose Logging",
            "Write every step of a task to the output of **Tasks**.",
            false,
        ),
    ]
}
