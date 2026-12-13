use super::*;
use gpui::AsyncApp;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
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
    command(cx, LIST_PORTS);
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(&app.picker,
        Some(Picker::Extension { title: Some(title), .. }) if title == "Forwarded Ports")
        && app.choices.len() == 1
        && app.choices[0].title.ends_with(&remote.to_string()));
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.choices.len() == 2
        && app.choices[1].title == "Stop Forwarding");
    key(cx, "down");
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s.starts_with("Stopped forwarding ")));
    assert!(TcpListener::bind(local).is_ok());
    println!("Verified explicit loopback approval, port attributes, browser proxy, list and stop.");
}
