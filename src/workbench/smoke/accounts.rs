//! The Accounts button and the gear: what extensions wait for, who may use an
//! account, signing out, and the buttons in the title bar.
use super::*;
use accounts::{ACCOUNTS, AccountAction, MANAGE, Step};
use gpui::{AnyWindowHandle, AsyncApp, Pixels, Point};
use menu_key_probe::opened;

/// Two extensions share the accounts that the first one brings.
const PROVIDER: &str = "const { authentication, commands, EventEmitter, window } = require('vscode');
exports.activate = context => {
  const session = (id, name) => ({ id, accessToken: 'secret', scopes: ['notes'], account: { id: name, label: name } });
  let sessions = [session('1', 'Alice'), session('2', 'Bob')];
  const changed = new EventEmitter();
  context.subscriptions.push(authentication.registerAuthenticationProvider('people', 'People', {
    onDidChangeSessions: changed.event,
    getSessions: async scopes => sessions.filter(one => !scopes || String(one.scopes) === String(scopes)),
    createSession: async () => {
      const added = session('3', 'Carol');
      sessions = [...sessions, added];
      changed.fire({ added: [added], removed: [], changed: [] });
      return added;
    },
    removeSession: async id => {
      const removed = sessions.filter(one => one.id === id);
      sessions = sessions.filter(one => one.id !== id);
      changed.fire({ added: [], removed, changed: [] });
    },
  }, { supportsMultipleAccounts: true }));
};
";

const CLIENT: &str = "const { authentication, commands, window } = require('vscode');
exports.activate = context => {
  const status = window.createStatusBarItem();
  status.show();
  const command = (name, options) => commands.registerCommand('notes.' + name, async () => {
    status.text = 'Asking';
    const session = await authentication.getSession('people', ['notes'], options).catch(() => ({ account: { label: 'refused' } }));
    status.text = 'Notes of ' + (session?.account.label ?? 'nobody');
  });
  context.subscriptions.push(status, command('wait', {}), command('ask', { createIfNone: true }), command('look', { silent: true }));
};
";

pub(super) fn launch(root: &Path) -> Launch {
    let folder = root.with_file_name("accounts");
    let extension = |name: &str, title: &str, contributes: Value, code: &str| {
        let dir = root.with_file_name(name);
        fs::create_dir_all(&dir).unwrap();
        let package = json!({"name":name, "displayName":title, "publisher":"fixture", "version":"1.0.0",
            "engines":{"vscode":"*"}, "main":"./extension.cjs", "activationEvents":["*"],
            "contributes":contributes});
        fs::write(dir.join("package.json"), package.to_string()).unwrap();
        fs::write(dir.join("extension.cjs"), code).unwrap();
        dir
    };
    fs::create_dir_all(&folder).unwrap();
    let people = json!({"authentication":[{"id":"people","label":"People"}]});
    let commands: Vec<_> = (["wait", "ask", "look"].iter())
        .map(|name| json!({"command":format!("notes.{name}"), "title":format!("Notes: {name}")}))
        .collect();
    Launch {
        project: workspace::Project::open(vec![folder]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            extension("people", "People", people, PROVIDER),
            extension("notes", "Notes", json!({"commands":commands}), CLIENT),
        ],
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let act = |cx: &mut AsyncApp, step: Step| {
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_action(Box::new(AccountAction(step)), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let names = |app: &Workbench| {
        let all = app.accounts.now.providers.iter();
        all.flat_map(|one| one.accounts.clone()).collect::<Vec<_>>()
    };
    let says = |app: &Workbench, text: &str| app.status.iter().any(|one| one.entry.text == text);
    let listed = |app: &Workbench| match &app.picker {
        Some(Picker::Extension {
            items: Some(items), ..
        }) => items
            .iter()
            .map(|item| item.label.clone())
            .collect::<Vec<_>>(),
        _ => vec![],
    };
    // Where a click on a button opens its menu.
    let press = |cx: &mut AsyncApp, id: &'static str| -> Point<Pixels> {
        opened();
        let at = view.read_with(cx, |app, _| app.button_bounds(id).unwrap().center());
        click(cx, f32::from(at.x), f32::from(at.y));
        draw(cx, "");
        let mut menus = opened();
        assert_eq!(menus.len(), 1, "{menus:?}");
        let (about, at) = menus.pop().unwrap();
        assert_eq!(about, id);
        at
    };
    let of = |account: &str| (String::from("people"), account.to_owned());

    cx.update(answers::install_all);
    wait_for!(|app: &Workbench, _: &App| names(app) == ["Alice", "Bob"]);
    view.read_with(cx, |app, cx| {
        let ids = app.parts.activity.ids();
        assert_eq!(ids[ids.len() - 2..], [ACCOUNTS, MANAGE]);
        assert_eq!(app.accounts_hint(), "Accounts");
        assert_eq!(app.manage_hint(cx), "Manage");
    });

    // An extension that asks for a session without a question gets a mark.
    execute(cx, "notes.wait");
    wait_for!(|app: &Workbench, _: &App| app.account_badge() == Some(1));
    wait_for!(|app: &Workbench, _: &App| says(app, "Notes of nobody"));
    draw(cx, "accounts-badge");
    let (rail, width) = view.read_with(cx, |app, _| {
        let place = app.button_bounds(ACCOUNTS).unwrap();
        (place.top(), app.activity_width())
    });
    let at = press(cx, ACCOUNTS);
    assert_eq!((f32::from(at.x).round(), at.y), (width - 1., rail));
    let request = view.read_with(cx, |app, _| app.accounts.now.requests[0].clone());
    assert_eq!(request.title, "Grant access to People for Notes... (1)");
    act(cx, Step::Request(request.id));
    let all = ["Alice", "Bob", "Sign in to another account"];
    wait_for!(|app: &Workbench, _: &App| listed(app) == all);
    draw(cx, "accounts-choice");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.account_badge().is_none());
    execute(cx, "notes.look");
    wait_for!(|app: &Workbench, _: &App| says(app, "Notes of Alice"));
    let used = |app: &Workbench, _: &App| app.accounts.now.clients == ["fixture.notes"];
    wait_for!(used);

    // Taking the access back, in the list of the account.
    let (provider, account) = of("Alice");
    act(cx, Step::Trust { provider, account });
    wait_for!(|app: &Workbench, _: &App| listed(app) == ["Notes"]);
    draw(cx, "accounts-trust");
    view.read_with(cx, |app, _| {
        let Some(Picker::Extension { checked, title, .. }) = &app.picker else {
            panic!("no list")
        };
        assert_eq!(title.as_deref(), Some("Manage Trusted Extensions"));
        assert!(checked.as_ref().is_some_and(|checked| checked.len() == 1));
    });
    key(cx, "down");
    key(cx, "space");
    draw(cx, "");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
    execute(cx, "notes.look");
    wait_for!(|app: &Workbench, _: &App| says(app, "Notes of nobody"));

    // An extension that needs an account asks. This one gets another one.
    let question = "The extension 'Notes' wants to sign in using People.";
    cx.update(|cx| answers::expect(cx, question, "Cancel"));
    execute(cx, "notes.ask");
    wait_for!(|app: &Workbench, _: &App| says(app, "Notes of refused"));
    cx.update(|cx| answers::expect(cx, question, "Allow"));
    execute(cx, "notes.ask");
    wait_for!(|app: &Workbench, _: &App| listed(app) == all);
    key(cx, "up");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| says(app, "Notes of Carol"));
    wait_for!(|app: &Workbench, _: &App| names(app) == ["Alice", "Bob", "Carol"]);

    // Which account it uses, from the menu of the extension.
    act(cx, Step::Preferences(Some("fixture.notes".into())));
    let choices = ["Alice", "Bob", "Carol", "Use a new account..."];
    wait_for!(|app: &Workbench, _: &App| listed(app) == choices);
    draw(cx, "accounts-preferences");
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());

    let (provider, account) = of("Carol");
    cx.update(|cx| answers::expect(cx, "Sign out of Carol?", "Sign Out"));
    act(cx, Step::SignOut { provider, account });
    wait_for!(|app: &Workbench, _: &App| names(app) == ["Alice", "Bob"]);
    execute(cx, "notes.look");
    wait_for!(|app: &Workbench, _: &App| says(app, "Notes of nobody"));

    // The same through commands, with a step back.
    execute(cx, "workbench.action.manageAccounts");
    wait_for!(|app: &Workbench, _: &App| listed(app) == ["Alice", "Bob"]);
    key(cx, "enter");
    let steps = ["Manage Trusted Extensions", "Sign Out"];
    wait_for!(|app: &Workbench, _: &App| listed(app) == steps);
    view.read_with(cx, |app, _| app.press_back());
    wait_for!(|app: &Workbench, _: &App| listed(app) == ["Alice", "Bob"]);
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());

    // The button hides, and the menus work without it.
    act(cx, Step::Toggle);
    view.read_with(cx, |app, _| {
        let ids = app.parts.activity.ids();
        assert!(
            !ids.iter().any(|id| *id == ACCOUNTS) && ids.last().is_some_and(|id| *id == MANAGE)
        );
    });
    act(cx, Step::Run(ACCOUNTS));
    assert_eq!(
        opened(),
        [(ACCOUNTS.to_owned(), gpui::point(px(0.), px(35.)))]
    );
    act(cx, Step::Toggle);

    // With the icons in the side bar, both are in the title bar.
    view.update(cx, |app, cx| {
        app.settings.user["workbench.activityBar.location"] = json!("top");
        app.apply_settings(cx);
    });
    execute(cx, "notes.wait");
    wait_for!(|app: &Workbench, _: &App| app.account_badge() == Some(1));
    draw(cx, "accounts-title");
    let [people, gear] = view.read_with(cx, |app, _| {
        [ACCOUNTS, MANAGE].map(|id| app.button_bounds(id).unwrap())
    });
    assert!(
        people.right() < gear.left() && gear.bottom() < px(40.),
        "{people:?} {gear:?}"
    );
    assert_eq!(press(cx, ACCOUNTS), people.bottom_left());
    assert_eq!(press(cx, MANAGE), gear.bottom_left());
    act(cx, Step::Run("settings"));
    view.read_with(cx, |app, _| {
        assert!(matches!(app.tabs[app.active], Tab::Settings(_)))
    });
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified the Accounts button, waiting extensions, the choice of an account, trusted extensions, preferences, signing out, hiding the button, and both buttons in the title bar."
    );
}
