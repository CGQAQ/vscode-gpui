//! What the options of a start change for all of its windows. Nothing of it is
//! remembered.
use super::{argv::Args, develop::Develop};
use std::{collections::BTreeMap, net::TcpListener, sync::RwLock};

/// The port where debuggers look for a Node.js program.
const INSPECTOR: u16 = 9229;
/// How many ports after a taken one are worth a try.
const TRIES: u16 = 10;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Session {
    /// Extensions that stay off, in small letters.
    pub without: Vec<String>,
    pub trusts_all: bool,
    pub skips_welcome: bool,
    /// Whether what it opens stays out of the recent list.
    pub forgets: bool,
    /// Nobody looks for a new version of the app.
    pub stays_as_it_is: bool,
    /// Whether the log of the app goes to the terminal too.
    pub verbose: bool,
    pub log: Log,
    pub inspect: Option<Inspect>,
    /// The extensions that somebody works on.
    pub develop: Develop,
}

/// The levels by their names in `log-levels.json`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub(crate) struct Log {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<&'static str>,
    pub extensions: BTreeMap<String, &'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Inspect {
    port: u16,
    /// Whether the extension host waits for a debugger.
    pause: bool,
}

static SESSION: RwLock<Option<&'static Session>> = RwLock::new(None);
static USUAL: Session = Session {
    without: vec![],
    trusts_all: false,
    skips_welcome: false,
    forgets: false,
    stays_as_it_is: false,
    verbose: false,
    log: Log {
        default: None,
        extensions: BTreeMap::new(),
    },
    inspect: None,
    develop: Develop::NONE,
};

pub(crate) fn session() -> &'static Session {
    let session = SESSION.read().unwrap_or_else(|error| error.into_inner());
    session.unwrap_or(&USUAL)
}

fn level(name: &str) -> Option<&'static str> {
    Some(match name.to_lowercase().as_str() {
        "trace" => "trace",
        "debug" => "debug",
        "info" => "info",
        "warn" => "warning",
        // Nothing is worse than an error here.
        "error" | "critical" => "error",
        "off" => "off",
        _ => return None,
    })
}

impl Session {
    /// The second part is what makes no sense.
    pub(super) fn read(args: &Args) -> (Self, Vec<String>) {
        let mut wrong = vec![];
        let mut log = Log::default();
        for entry in args.all("log") {
            let entry = entry.to_string_lossy();
            // An extension has a point in its ID.
            let (id, name) = match entry.rsplit_once([':', '=']) {
                Some((id, name)) if id.contains('.') => (Some(id), name),
                _ => (None, &*entry),
            };
            match (id, level(name)) {
                (_, None) => wrong.push(format!(
                    "Warning: '{entry}' is no log level. Use critical, error, warn, info, debug, trace or off."
                )),
                (Some(id), Some(level)) => {
                    log.extensions.insert(id.to_lowercase(), level);
                }
                (None, Some(level)) => {
                    log.default.get_or_insert(level);
                }
            }
        }
        let verbose = args.has("verbose");
        if verbose {
            log.default.get_or_insert("trace");
        }
        let mut inspect = None;
        for (name, pause) in [
            ("inspect-extensions", false),
            ("inspect-brk-extensions", true),
        ] {
            let Some(text) = args.text(name) else {
                continue;
            };
            match text.parse() {
                // The system finds a free one for 0.
                Ok(port) => inspect = Some(Inspect { port, pause }),
                _ if text.is_empty() => {
                    let port = INSPECTOR;
                    inspect = Some(Inspect { port, pause });
                }
                _ => wrong.push(format!("Warning: '{text}' is no port for '{name}'.")),
            }
        }
        let without = args.all("disable-extension").iter();
        let session = Self {
            without: without
                .map(|id| id.to_string_lossy().to_lowercase())
                .collect(),
            trusts_all: args.has("disable-workspace-trust"),
            skips_welcome: args.has("skip-welcome"),
            forgets: args.has("skip-add-to-recently-opened") || args.input.is_some(),
            stays_as_it_is: args.has("disable-updates"),
            verbose,
            log,
            inspect,
            develop: Develop::NONE,
        };
        (session, wrong)
    }

    /// From now on, `session` returns this one.
    pub(crate) fn begin(self) {
        let session = (self != USUAL).then(|| &*Box::leak(Box::new(self)));
        *SESSION.write().unwrap_or_else(|error| error.into_inner()) = session;
    }

    pub(super) fn develop(&mut self, develop: Develop) {
        // Tests start by themselves, so nobody is there to trust a folder.
        self.trusts_all |= develop.tests.is_some();
        self.skips_welcome |= develop.is_on();
        self.stays_as_it_is |= develop.tests.is_some();
        self.develop = develop;
    }

    pub fn is_usual(&self) -> bool {
        *self == USUAL
    }

    pub fn is_without(&self, id: &str) -> bool {
        self.without.iter().any(|off| off.eq_ignore_ascii_case(id))
    }
}

impl Inspect {
    /// The option for Node.js, and what to say about it. Another window can
    /// have the port already.
    pub fn option(self) -> (String, Option<String>) {
        let free = |port: &u16| TcpListener::bind(("127.0.0.1", *port)).is_ok();
        let mut ports = self.port..=self.port.saturating_add(TRIES);
        let port = ports.find(free).unwrap_or(self.port);
        let name = if self.pause { "inspect-brk" } else { "inspect" };
        let other = (port != self.port).then(|| {
            format!(
                "Provided debugging port {} is not free, using {port} instead.",
                self.port
            )
        });
        (format!("--{name}=127.0.0.1:{port}"), other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn read(args: &str) -> (Session, Vec<String>) {
        let args: Vec<_> = args.split_whitespace().map(OsString::from).collect();
        Session::read(&Args::parse(&args))
    }

    #[test]
    fn levels_are_for_all_logs_or_for_an_extension() {
        let (session, wrong) = read("--log WARN --log Pub.Tool:trace --log=a.b=critical");
        assert!(wrong.is_empty());
        assert_eq!(session.log.default, Some("warning"));
        let own = [("a.b".to_owned(), "error"), ("pub.tool".into(), "trace")];
        assert_eq!(session.log.extensions, BTreeMap::from(own));
        let text = serde_json::to_string(&read("--log a.b:off").0.log).unwrap();
        assert_eq!(text, r#"{"extensions":{"a.b":"off"}}"#);

        let (session, wrong) = read("--log loud --log a.b:quiet");
        assert_eq!((session, wrong.len()), (USUAL.clone(), 2));
        assert!(wrong[0].starts_with("Warning: 'loud' is no log level."));
        // More words don't change what somebody asked for.
        assert_eq!(read("--verbose").0.log.default, Some("trace"));
        assert_eq!(read("--verbose --log error").0.log.default, Some("error"));
    }

    #[test]
    fn a_start_is_the_usual_one_without_options() {
        assert_eq!(read("a.txt -n --profile Rust").0, USUAL);
        let (session, wrong) = read(
            "--disable-extension Pub.One --disable-extension pub.two --skip-welcome --disable-workspace-trust",
        );
        assert!(session.is_without("pub.ONE") && !session.is_without("pub.three"));
        assert!(session.trusts_all && session.skips_welcome && !session.forgets);
        assert!(wrong.is_empty() && session.inspect.is_none() && !session.stays_as_it_is);
        assert!(read("--disable-updates").0.stays_as_it_is);
    }

    #[test]
    fn a_taken_port_is_passed_over() {
        let inspect = |args: &str| read(args).0.inspect;
        let usual = Inspect {
            port: INSPECTOR,
            pause: true,
        };
        assert_eq!(inspect("--inspect-brk-extensions"), Some(usual));
        let (none, wrong) = read("--inspect-extensions=here");
        assert_eq!(none.inspect, None);
        assert_eq!(
            wrong,
            ["Warning: 'here' is no port for 'inspect-extensions'."]
        );

        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        let (option, text) = inspect(&format!("--inspect-extensions {port}"))
            .unwrap()
            .option();
        if port < u16::MAX {
            assert!(option.starts_with("--inspect=127.0.0.1:"));
            assert_ne!(option, format!("--inspect=127.0.0.1:{port}"));
            assert!(text.unwrap().contains("is not free"));
        }
    }
}
