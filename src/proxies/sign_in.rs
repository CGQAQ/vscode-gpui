//! Proxies that let nobody through without a sign-in. The window asks for it
//! once, for its own requests and for those of extensions.
use super::{Choice, account};
#[cfg(not(test))]
use crate::host::secrets::{self, Operation};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use ureq::{Proxy, ProxyProtocol};

/// After a no, other requests don't ask again for a while.
const PAUSE: Duration = Duration::from_secs(60);
/// Whether the system keeps passwords safe for later.
pub const KEEPS: bool = cfg!(any(windows, target_os = "macos"));

/// A proxy, without the name and the password that its address can have.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
pub struct Place {
    pub secure: bool,
    pub host: String,
    /// 0 stands for the usual one, if nobody has said it.
    pub port: u16,
    /// The other computer whose extensions want to use it.
    #[serde(default)]
    pub on: Option<String>,
}

impl Place {
    pub fn of(proxy: &Proxy) -> Self {
        Self {
            secure: proxy.protocol() == ProxyProtocol::Https,
            host: proxy.host().to_ascii_lowercase(),
            port: proxy.port(),
            on: None,
        }
    }

    /// As settings and the safe of the system name it.
    pub fn address(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        let on = self.on.iter().map(|on| format!(" on {on}"));
        format!("{scheme}://{self}{}", on.collect::<String>())
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.port {
            0 => write!(f, "{}", self.host),
            port => write!(f, "{}:{port}", self.host),
        }
    }
}

/// What a proxy takes from somebody who wants to get through.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub place: Place,
    pub password: bool,
    pub account: bool,
    /// It did not like what it got.
    pub refused: bool,
    /// How many answers the user had given for it before.
    pub after: u64,
}

impl fmt::Display for Wanted {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.refused {
            true => write!(f, "The proxy {} did not accept the sign-in", self.place),
            false => write!(f, "The proxy {} wants a sign-in", self.place),
        }
    }
}

impl std::error::Error for Wanted {}

#[derive(Clone, PartialEq)]
pub struct Password {
    pub user: String,
    pub password: String,
}

impl Password {
    pub fn header(&self) -> String {
        let both = format!("{}:{}", self.user, self.password);
        format!("Basic {}", account::encode(both.as_bytes()))
    }
}

pub enum Answer {
    /// `keep` is for the time after this start of the app.
    Password {
        password: Password,
        keep: bool,
    },
    Account,
}

/// A question for the user. Dropping it is a no.
pub struct Question {
    pub wanted: Wanted,
    /// The name that did not work.
    pub user: String,
    answer: async_channel::Sender<Answer>,
}

impl Question {
    pub fn answer(self, answer: Answer) {
        let _ = self.answer.try_send(answer);
    }
}

#[derive(Default)]
struct Known {
    passwords: HashMap<Place, Arc<Password>>,
    /// Those that were looked for in the safe of the system.
    looked: HashSet<Place>,
    /// These may know the account of the user.
    accounts: HashSet<Place>,
    answers: HashMap<Place, u64>,
    refused: HashMap<Place, Instant>,
}

static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
static WINDOW: OnceLock<async_channel::Sender<Question>> = OnceLock::new();

fn known<T>(use_it: impl FnOnce(&mut Known) -> T) -> T {
    let known = KNOWN.get_or_init(Default::default);
    use_it(&mut known.lock().unwrap_or_else(|error| error.into_inner()))
}

/// The questions that a window has to ask.
pub fn questions() -> async_channel::Receiver<Question> {
    let (send, receive) = async_channel::unbounded();
    let _ = WINDOW.set(send);
    receive
}

/// Tests must not touch what the user keeps.
#[cfg(test)]
mod safe {
    use super::*;
    pub fn read(_: &Place) -> Option<Password> {
        None
    }
    pub fn write(_: &Place, _: Option<&Password>) {}
}

#[cfg(not(test))]
mod safe {
    use super::*;
    use serde_json::json;

    const OWNER: &str = "code-gpui.proxies";

    pub fn read(place: &Place) -> Option<Password> {
        let key = place.address();
        let found = secrets::perform(OWNER, Operation::Get { key }).ok()?;
        let [user, password] = serde_json::from_str(found.as_str()?).ok()?;
        Some(Password { user, password })
    }

    pub fn write(place: &Place, password: Option<&Password>) {
        let key = place.address();
        let _ = secrets::perform(
            OWNER,
            match password {
                Some(Password { user, password }) => {
                    let value = json!([user, password]).to_string();
                    Operation::Store { key, value }
                }
                None => Operation::Delete { key },
            },
        );
    }
}

/// How many answers there are for a proxy.
pub fn answers(place: &Place) -> u64 {
    known(|known| known.answers.get(place).copied().unwrap_or_default())
}

/// The name and the password for a proxy, if the user has given them.
pub fn password(place: &Place) -> Option<Arc<Password>> {
    if KEEPS && known(|known| known.looked.insert(place.clone())) {
        let found = safe::read(place);
        known(|known| {
            if let Some(found) = found {
                let entry = known.passwords.entry(place.clone());
                entry.or_insert_with(|| Arc::new(found));
            }
        });
    }
    known(|known| known.passwords.get(place).cloned())
}

/// Whether a proxy may know the account of the user.
pub fn may_tell(place: &Place, choice: &Choice) -> bool {
    choice.accounts.contains(&place.address()) || known(|known| known.accounts.contains(place))
}

/// Ask the user, and keep the answer. Tells whether another try makes sense.
/// This waits, so never call it where a window is drawn.
pub fn ask(wanted: &Wanted) -> bool {
    // One question at a time. Its answer is often good for the next one too.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|error| error.into_inner());
    let place = &wanted.place;
    if answers(place) != wanted.after {
        return true;
    }
    let refused = known(|known| known.refused.get(place).copied());
    if refused.is_some_and(|at| at.elapsed() < PAUSE) {
        return false;
    }
    let Some(window) = WINDOW.get() else {
        return false;
    };
    let old = password(place).filter(|_| wanted.refused);
    let (answer, receive) = async_channel::bounded(1);
    let question = Question {
        wanted: wanted.clone(),
        user: old.map(|old| old.user.clone()).unwrap_or_default(),
        answer,
    };
    let answer = match window.send_blocking(question) {
        Ok(()) => receive.recv_blocking().ok(),
        Err(_) => None,
    };
    let Some(answer) = answer else {
        known(|known| known.refused.insert(place.clone(), Instant::now()));
        return false;
    };
    take(place, answer);
    true
}

fn take(place: &Place, answer: Answer) {
    if let Answer::Password { password, keep } = &answer {
        safe::write(place, keep.then_some(password));
    }
    known(|known| {
        match answer {
            Answer::Password { password, .. } => {
                known.looked.insert(place.clone());
                known.accounts.remove(place);
                known.passwords.insert(place.clone(), Arc::new(password));
            }
            Answer::Account => {
                known.accounts.insert(place.clone());
            }
        }
        *known.answers.entry(place.clone()).or_default() += 1;
    });
}

/// The password for an extension, whose earlier `tries` did not work.
pub fn for_extension(place: Place, tries: u64) -> Option<Arc<Password>> {
    let after = answers(&place);
    if tries == 0
        && let Some(password) = password(&place)
    {
        return Some(password);
    }
    let wanted = Wanted {
        password: true,
        account: false,
        refused: tries > 0,
        after,
        place,
    };
    ask(&wanted).then(|| password(&wanted.place)).flatten()
}

/// The proof for an extension who the user is. `password` tells that the
/// proxy takes one too.
pub fn ticket(place: Place, password: bool, choice: &Choice) -> Option<String> {
    // Nobody hears of it before the user agrees.
    let ticket = account::ticket(&place.host, &choice.principal)?;
    if password && self::password(&place).is_some() {
        return None;
    }
    if !may_tell(&place, choice) {
        let wanted = Wanted {
            password,
            account: true,
            refused: false,
            after: answers(&place),
            place: place.clone(),
        };
        if !ask(&wanted) || !may_tell(&place, choice) {
            return None;
        }
    }
    Some(ticket)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn question(wanted: Wanted) -> Question {
        Question {
            wanted,
            user: String::new(),
            answer: async_channel::bounded(1).0,
        }
    }

    /// The user of this test gives these answers. Others wait for them.
    pub fn answer_with(mut next: impl FnMut(&Question) -> Option<Answer> + Send + 'static) {
        let questions = questions();
        std::thread::spawn(move || {
            while let Ok(question) = questions.recv_blocking() {
                if let Some(answer) = next(&question) {
                    question.answer(answer);
                }
            }
        });
    }

    pub fn word(user: &str, password: &str) -> Password {
        let [user, password] = [user, password].map(str::to_owned);
        Password { user, password }
    }
}
