use super::*;
use gpui::AsyncApp;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let target = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let remote = target.local_addr().unwrap();
    let port = remote.port();
    cx.update(|cx| modal::install_for(cx, Some(port)));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("local.ports-test"));
    view.read_with(cx, |app, _| {
        app.send(json!({
            "type":"command", "id":"ports.test", "args":["attributes",{"selector":{"portRange":port},"action":5}]
        }));
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s == "true"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap();
    };
    command(cx, FORWARD_PORT);
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(&app.picker,
        Some(Picker::Extension { items: None, title: Some(title), .. }) if title == "Forward a Port"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            // The view opened behind the question.
            assert!(app.bottom_visible && app.bottom == Bottom::Ports);
            app.query
                .update(cx, |input, cx| input.set_value(port.to_string(), w, cx));
        })
        .unwrap();
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s.starts_with("Forwarding 127.0.0.1:")));
    command(cx, VERIFY_PORT);
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(&app.picker,
        Some(Picker::Extension { title: Some(title), .. }) if title == "Verify Browser Connection")
        && app.choices.len() == 1
        && app.choices[0].title.ends_with(&remote.to_string()));
    let local = view.read_with(cx, |app, _| {
        app.choices[0]
            .title
            .split_once(" → ")
            .unwrap()
            .0
            .parse::<SocketAddr>()
            .unwrap()
    });
    assert!(local.ip().is_loopback() && local != remote);
    assert!(TcpListener::bind(local).is_err());
    let server = std::thread::spawn(move || {
        let (mut stream, peer) = target.accept().unwrap();
        assert!(peer.ip().is_loopback());
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let request = format!("HEAD / HTTP/1.1\r\nHost: {local}\r\nConnection: close\r\n\r\n");
        let mut received = vec![0; request.len()];
        stream.read_exact(&mut received).unwrap();
        assert_eq!(received, request.as_bytes());
        stream
            .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .unwrap();
        target
    });
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.output.iter().any(
        |s| s == &format!("Browser connection verified at {local} · HTTP 204")
    ));
    let _target = server.join().unwrap();
    // The view has a row for the port, and one that forwards another.
    command(cx, LIST_PORTS);
    for shown in [false, true] {
        command(cx, ports::TOGGLE);
        view.read_with(cx, |app, _| {
            assert_eq!(app.bottom_visible && app.bottom == Bottom::Ports, shown);
        });
    }
    draw(cx, "ports-view");
    let name = remote.to_string();
    view.read_with(cx, |app, _| {
        assert!(app.bottom_visible && app.bottom == Bottom::Ports);
        let port = app.ports.chosen().unwrap();
        assert_eq!((&port.key, &port.address), (&name, &local.to_string()));
        assert_eq!(app.ports.rows().len(), 2);
    });
    let edits = |kind| {
        move |app: &Workbench, _: &App| {
            (app.ports.edit.as_ref()).is_some_and(|edit| edit.kind == kind)
        }
    };
    let set = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                (app.ports.input).update(cx, |input, cx| input.set_value(text.to_owned(), w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    // F2 names it. Escape leaves the name as it was.
    for (text, end, label) in [("Site", "enter", "Site"), ("Other", "escape", "Site")] {
        key(cx, "f2");
        wait_until!(view, cx, edits(ports::Kind::Label));
        set(cx, text);
        draw(cx, "ports-label");
        key(cx, end);
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .ports
            .edit
            .is_none()
            && app.ports.chosen().is_some_and(|port| port.label == label));
        draw(cx, "");
    }
    // The protocol is a setting of the user, and changes the link.
    command(cx, ports::HTTPS);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        (app.ports.chosen()).is_some_and(|port| port.url() == format!("https://{local}"))
    });
    // A port that is there already is refused while it is typed.
    key(cx, "end");
    draw(cx, "");
    key(cx, "enter");
    wait_until!(view, cx, edits(ports::Kind::New));
    set(cx, &port.to_string());
    draw(cx, "ports-refused");
    key(cx, "enter");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.port_error(cx), Some("Port is already forwarded"));
        assert!(app.ports.edit.is_some());
    });
    key(cx, "escape");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .ports
        .edit
        .is_none());
    draw(cx, "");
    // Delete stops the chosen port.
    key(cx, "home");
    draw(cx, "");
    key(cx, "delete");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .ports
        .all
        .is_empty()
        && (app.output.iter()).any(|s| s.starts_with("Stopped forwarding ")));
    draw(cx, "ports-none");
    assert!(TcpListener::bind(local).is_ok());
    println!(
        "Verified explicit loopback approval, port attributes, browser proxy, the Ports view and stop."
    );
}
