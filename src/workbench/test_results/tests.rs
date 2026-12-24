use super::*;

fn patch(value: Value) -> RunPatch {
    let mut run = json!({
        "id": "a", "order": 1, "name": "Test run at 10:00", "running": true,
        "continuous": false, "quiet": false, "output": [], "tests": [],
        "tasks": [{"name": "Node tests", "running": true, "coverage": false}],
    });
    for (key, value) in value.as_object().unwrap() {
        run[key] = value.clone();
    }
    serde_json::from_value(run).unwrap()
}

fn test(id: &str, state: &str, messages: Value) -> Value {
    json!({
        "id": id, "label": format!("test {id}"), "parents": ["Math"], "run": true, "debug": false,
        "states": [state], "messages": messages,
    })
}

fn error(text: &str) -> Value {
    json!({"task": 0, "text": text, "markdown": false, "stack": []})
}

fn rows(tree: &Tree) -> Vec<(usize, &str)> {
    tree.rows
        .iter()
        .map(|row| (row.depth, row.key.as_str()))
        .collect()
}

fn message(run: &str, test: &str, message: usize) -> Subject {
    Subject {
        run: run.into(),
        task: 0,
        test: Some(test.into()),
        message: Some(message),
    }
}

#[test]
fn a_run_grows_with_each_patch() {
    let mut runs = Runs::default();
    let news = runs.apply(
        vec![patch(json!({
            "output": [{"task": 0, "text": "one\ntwo\n"}],
            "tests": [test("x", "running", json!([{"task": 0, "from": 0, "to": 4}]))],
        }))],
        &[],
    );
    assert_eq!(news.started, ["a"]);
    assert!(news.failed.is_empty());
    let news = runs.apply(
        vec![patch(json!({
            "running": false,
            "output": [{"task": 0, "text": "three\n"}],
            "tests": [test("x", "failed", json!([{"task": 0, "from": 8, "to": 14}, error("bad")]))],
        }))],
        &[],
    );
    assert!(news.started.is_empty());
    assert_eq!(news.failed, [message("a", "x", 0)]);
    let mut subject = message("a", "x", 0);
    assert_eq!(runs.text(&subject).unwrap(), "bad");
    subject.message = None;
    assert_eq!(runs.text(&subject).unwrap(), "one\nthree\n");
    subject.test = None;
    assert_eq!(runs.text(&subject).unwrap(), "one\ntwo\nthree\n");
    // The same failure isn't news again.
    let again = runs.apply(
        vec![patch(json!({"tests": [test("x", "failed", json!([]))]}))],
        &[],
    );
    assert!(again.failed.is_empty());
}

#[test]
fn the_tree_has_the_newest_run_and_older_ones_below() {
    let mut runs = Runs::default();
    let run = |id: &str, order: u64, running: bool, tests: Value| {
        patch(json!({"id": id, "order": order, "running": running, "tests": tests}))
    };
    runs.apply(
        vec![run(
            "a",
            1,
            false,
            json!([
                test("ok", "passed", json!([])),
                test("one", "failed", json!([error("bad")])),
                test(
                    "two",
                    "errored",
                    json!([error("worse"), error("and\nmore")])
                ),
                test("later", "queued", json!([])),
            ]),
        )],
        &[],
    );
    let mut tree = Tree::default();
    tree.rebuild(&runs);
    // What went wrong comes first. One message needs no row of its own.
    let newest = [
        (0, "a/0"),
        (1, "a/0/two"),
        (2, "a/0/two#0"),
        (2, "a/0/two#1"),
        (1, "a/0/one"),
        (1, "a/0/ok"),
    ];
    assert_eq!(rows(&tree), newest);
    assert_eq!(tree.subject(4, &runs), Some(message("a", "one", 0)));
    assert_eq!(tree.subject(1, &runs), Some(message("a", "two", 0)));
    // Coverage has a row of its own, once the task is done.
    let task = |running| json!([{"name": "Node tests", "running": running, "coverage": true}]);
    for (running, shown) in [(true, false), (false, true)] {
        runs.apply(
            vec![patch(json!({"running": false, "tasks": task(running)}))],
            &[],
        );
        tree.rebuild(&runs);
        assert_eq!(rows(&tree)[1].1 == "coverage-a/0", shown);
    }
    runs.apply(vec![patch(json!({"running": false}))], &[]);

    // A new run takes the place at the top.
    runs.apply(
        vec![run("b", 2, true, json!([test("ok", "running", json!([]))]))],
        &[],
    );
    tree.rebuild(&runs);
    assert_eq!(rows(&tree), [(0, "b/0"), (1, "b/0/ok"), (0, "older")]);
    tree.toggle(2, &runs);
    tree.toggle(3, &runs);
    // With one task, a past run has its tests right below it.
    let all = rows(&tree);
    assert_eq!(
        all[..5],
        [
            (0, "b/0"),
            (1, "b/0/ok"),
            (0, "older"),
            (1, "a"),
            (2, "a/0/two"),
        ]
    );
    assert_eq!(tree.rows[3].kind, Kind::Run(1));
    assert_eq!(
        (worst(&runs[0]), worst(&runs[1])),
        (State::Running, State::Errored)
    );

    // Clearing keeps what still runs.
    runs.apply(vec![], &["a".into()]);
    tree.rebuild(&runs);
    assert_eq!(rows(&tree), [(0, "b/0"), (1, "b/0/ok")]);
}

#[test]
fn a_result_opens_the_rows_above_it() {
    let mut runs = Runs::default();
    let tests = json!([
        test("one", "failed", json!([error("bad")])),
        test("two", "failed", json!([error("worse"), error("more")])),
    ]);
    runs.apply(
        vec![
            patch(json!({"id": "a", "order": 1, "running": false, "tests": tests})),
            patch(json!({"id": "b", "order": 2, "running": false})),
        ],
        &[],
    );
    let mut tree = Tree::default();
    tree.reveal(&message("a", "two", 1), &runs);
    let at = tree.position().unwrap();
    assert_eq!(tree.rows[at].key, "a/0/two#1");
    tree.reveal(&message("a", "one", 0), &runs);
    assert_eq!(tree.rows[tree.position().unwrap()].key, "a/0/one");
    let task = |run: &str| Subject {
        test: None,
        message: None,
        ..message(run, "", 0)
    };
    tree.reveal(&task("a"), &runs);
    assert_eq!(tree.rows[tree.position().unwrap()].kind, Kind::Run(1));
    tree.reveal(&task("b"), &runs);
    assert_eq!(tree.position(), Some(0));
}

#[test]
fn messages_of_the_newest_run_go_around() {
    let mut runs = Runs::default();
    assert_eq!(runs.step(None, false), None);
    assert_eq!(runs.step(None, true), None);
    let tests = json!([
        test("one", "failed", json!([error("bad")])),
        test("ok", "passed", json!([])),
        test("two", "failed", json!([error("worse"), error("more")])),
    ]);
    runs.apply(
        vec![
            patch(json!({"id": "a", "order": 1, "tests": tests, "running": false})),
            patch(json!({"id": "old", "order": 0, "tests": tests, "running": false})),
        ],
        &[],
    );
    let all = [
        message("a", "one", 0),
        message("a", "two", 0),
        message("a", "two", 1),
    ];
    assert_eq!(runs.messages(), all);
    assert_eq!(runs.step(None, false).as_ref(), Some(&all[0]));
    assert_eq!(runs.step(None, true).as_ref(), Some(&all[2]));
    assert_eq!(runs.step(Some(&all[0]), false).as_ref(), Some(&all[1]));
    assert_eq!(runs.step(Some(&all[2]), false).as_ref(), Some(&all[0]));
    assert_eq!(runs.step(Some(&all[0]), true).as_ref(), Some(&all[2]));
    // A message of an older run starts over.
    let past = message("old", "two", 0);
    assert_eq!(runs.step(Some(&past), false).as_ref(), Some(&all[0]));
    assert_eq!(runs.last_message("two").as_ref(), Some(&all[2]));
    assert_eq!(runs.last_message("ok"), None);
}

#[test]
fn a_message_can_compare_two_values() {
    let mut runs = Runs::default();
    let mut both = error("not equal");
    both["expected"] = json!("1");
    both["actual"] = json!("2");
    both["location"] = json!({
        "uri": "file:///a.js", "path": "/a.js",
        "start": {"line": 3, "character": 1}, "end": {"line": 3, "character": 5},
    });
    both["stack"] = json!([{"label": "run"}]);
    runs.apply(
        vec![patch(
            json!({"tests": [test("x", "failed", json!([both]))]}),
        )],
        &[],
    );
    let subject = message("a", "x", 0);
    let failure = runs.failure(&subject).unwrap();
    assert_eq!(failure.expected.as_deref(), Some("1"));
    assert_eq!(failure.location.as_ref().unwrap().start.line, 3);
    assert_eq!(failure.stack[0].at, None);
    let [old, new] = viewer::compared(&subject);
    assert!(old != new && url::Url::parse(&old).is_ok());
    // The same message goes back to its tab, another one gets its own.
    assert_eq!(viewer::compared(&subject), [old.clone(), new]);
    assert_ne!(viewer::compared(&message("a", "x", 1))[0], old);
}

#[test]
fn an_extension_finds_the_error_of_a_test_or_the_first_of_its_group() {
    let mut runs = Runs::default();
    let at = json!({"uri": "file:///a.js", "path": "/a.js",
        "start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 4}});
    let test = |id: &str, state: &str, messages: Value| {
        let mut test = test(id, state, messages);
        test["at"] = at.clone();
        test
    };
    let run = |id: &str, order: u64, tests: Value| {
        patch(json!({"id": id, "order": order, "running": false, "tests": tests}))
    };
    let printed = json!([{"task": 0, "from": 0, "to": 4}]);
    let old = json!([
        test("c\0math", "unset", json!([])),
        test("c\0math\0adds", "passed", json!([error("only a note")])),
        test(
            "c\0math\0divides",
            "failed",
            json!([error("bad"), error("worse")])
        ),
        test("c\0math\0rounds", "errored", printed),
        test("c\0maths", "failed", json!([error("another group")])),
    ]);
    runs.apply(vec![run("a", 1, old)], &[]);
    assert_eq!(
        runs.first_error("c\0math"),
        Some(message("a", "c\0math\0divides", 1))
    );
    assert_eq!(runs.first_error("c\0math\0adds"), None);
    // Without a message there is still what it wrote.
    let mut output = message("a", "c\0math\0rounds", 0);
    output.message = None;
    assert_eq!(runs.first_error("c\0math\0rounds"), Some(output));
    assert_eq!(runs.first_error("c\0text"), None);

    // The newest run that says how it went decides, not one where it waits.
    let waits = json!([test("c\0math\0divides", "unset", json!([]))]);
    runs.apply(vec![run("b", 2, waits)], &[]);
    assert_eq!(
        runs.first_error("c\0math\0divides").unwrap().run,
        "a".to_owned()
    );
    let passes = json!([test("c\0math\0divides", "passed", json!([]))]);
    runs.apply(vec![run("c", 3, passes)], &[]);
    assert_eq!(runs.first_error("c\0math\0divides"), None);
}
