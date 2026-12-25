//! Answers to questions of programs that someone always answers in the same
//! way, such as whether to end a batch job.
use std::time::{Duration, Instant};

/// A question that is there again so soon is the same one, drawn again.
const PAUSE: Duration = Duration::from_secs(1);

struct Rule {
    question: String,
    answer: String,
    /// How many bytes of the question the output ended with.
    seen: usize,
    given: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Answers {
    rules: Vec<Rule>,
    /// Windows draws everything again after the size changed. Until someone
    /// types, no question there is a new one.
    redrawn: bool,
    /// The program runs on Windows.
    pub redraws: bool,
}

impl Answers {
    pub fn set(&mut self, rules: &[(String, String)]) {
        let same = self
            .rules
            .iter()
            .map(|rule| (&rule.question, &rule.answer))
            .eq(rules.iter().map(|(question, answer)| (question, answer)));
        if same {
            return;
        }
        let rules = rules.iter().map(|(question, answer)| Rule {
            question: question.clone(),
            answer: answer.clone(),
            seen: 0,
            given: None,
        });
        self.rules = rules.collect();
    }

    pub fn typed(&mut self) {
        self.redrawn = false;
    }

    pub fn resized(&mut self) {
        self.redrawn = self.redraws;
    }

    /// Everything to type now that this output came.
    pub fn read(&mut self, output: &[u8], now: Instant) -> Vec<String> {
        let mut answers = vec![];
        if self.redrawn {
            return answers;
        }
        for rule in &mut self.rules {
            let resting = |given: Instant| now.saturating_duration_since(given) < PAUSE;
            if rule.given.is_some_and(resting) {
                continue;
            }
            let question = rule.question.as_bytes();
            for byte in output {
                if question[rule.seen] != *byte {
                    rule.seen = 0;
                }
                if question[rule.seen] == *byte {
                    rule.seen += 1;
                }
                if rule.seen == question.len() {
                    rule.seen = 0;
                    rule.given = Some(now);
                    answers.push(rule.answer.clone());
                    break;
                }
            }
        }
        answers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answers() -> Answers {
        let mut answers = Answers::default();
        let rule = |question: &str, answer: &str| (question.to_owned(), answer.to_owned());
        answers.set(&[rule("End? (Y/N)", "Y\r"), rule("é", "e")]);
        answers
    }

    #[test]
    fn a_question_can_come_in_pieces() {
        let (mut answers, now) = (answers(), Instant::now());
        assert!(answers.read(b"text EEnd? ", now).is_empty());
        assert_eq!(answers.read(b"(Y/N) more", now), ["Y\r"]);
        let [first, second] = "é".as_bytes() else {
            panic!()
        };
        assert!(answers.read(&[*first], now).is_empty());
        assert_eq!(answers.read(&[*second], now), ["e"]);
    }

    #[test]
    fn a_question_gets_one_answer_in_a_second() {
        let (mut answers, now) = (answers(), Instant::now());
        assert_eq!(answers.read(b"End? (Y/N)End? (Y/N)", now), ["Y\r"]);
        let soon = now + Duration::from_millis(500);
        assert!(answers.read(b"End? (Y/N)", soon).is_empty());
        assert_eq!(answers.read("é".as_bytes(), soon), ["e"]);
        let later = now + Duration::from_secs(2);
        assert_eq!(answers.read(b"End? (Y/N)", later), ["Y\r"]);
    }

    #[test]
    fn a_screen_that_is_drawn_again_asks_nothing_on_windows() {
        for windows in [true, false] {
            let (mut answers, now) = (answers(), Instant::now());
            answers.redraws = windows;
            answers.resized();
            let found = answers.read(b"End? (Y/N)", now).len();
            assert_eq!(found, usize::from(!windows));
            answers.typed();
            let later = now + Duration::from_secs(2);
            assert_eq!(answers.read(b"End? (Y/N)", later).len(), 1);
        }
    }
}
