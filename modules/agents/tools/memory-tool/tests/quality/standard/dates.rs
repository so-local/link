//! The span of time a question names relative to when it's asked ("two
//! weeks ago", "last Saturday"), as an agent that knows today's date would
//! pass it to search as `since` and `until`. A stand-in for the agent's own
//! reading, for LongMemEval's time questions: it reads only the common
//! English forms and names no span for the rest.

use std::sync::LazyLock;

use regex::Regex;

const DAY: i64 = 86_400;

const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// "<count> <unit>s ago", where the count is a numeral or a word.
static AGO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(\d+|an?|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|a couple of|a few) (day|week|month)s? ago\b")
        .expect("a valid pattern")
});

static LAST_DAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\blast (monday|tuesday|wednesday|thursday|friday|saturday|sunday)\b")
        .expect("a valid pattern")
});

/// The span, `since` and `until` in seconds since 1970, that `question`
/// names when asked at `asked`, in seconds since 1970; none when it names
/// none this reads.
pub(super) fn span(question: &str, asked: i64) -> Option<(i64, i64)> {
    let question = question.to_lowercase();
    let today = asked.div_euclid(DAY);
    // Days back to the middle of the span, and how far either side it reaches.
    let (back, reach) = if let Some(ago) = AGO.captures(&question) {
        let count = match &ago[1] {
            "a" | "an" | "one" => 1,
            "a couple of" | "two" => 2,
            "a few" | "three" => 3,
            word => match WORDS.iter().position(|w| *w == word) {
                Some(at) => at as i64 + 4,
                None => word.parse().ok()?,
            },
        };
        match &ago[2] {
            "day" => (count, 2),
            "week" => (count * 7, 4),
            _ => (count * 30, 15),
        }
    } else if let Some(last) = LAST_DAY.captures(&question) {
        let wanted = WEEKDAYS.iter().position(|d| *d == &last[1])? as i64;
        // 1970-01-01 was a Thursday, the fourth day from Monday.
        let weekday = (today + 3).rem_euclid(7);
        let back = (weekday - wanted).rem_euclid(7);
        (if back == 0 { 7 } else { back }, 1)
    } else if question.contains("last weekend") || question.contains("past weekend") {
        let weekday = (today + 3).rem_euclid(7);
        // Back to the Saturday before, the weekend's middle a half day on.
        let back = (weekday - 5).rem_euclid(7);
        (if back < 2 { back + 7 } else { back }, 2)
    } else if question.contains("yesterday") {
        (1, 1)
    } else if question.contains("last week") {
        (7, 4)
    } else if question.contains("last month") {
        (30, 15)
    } else {
        return None;
    };
    let middle = today - back;
    Some(((middle - reach) * DAY, (middle + reach + 1) * DAY))
}

/// The counts from four on, as words.
const WORDS: [&str; 9] = [
    "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
];

#[cfg(test)]
mod tests {
    use super::{DAY, span};

    /// Days since 1970 of a date in May 2023, when Tuesday was the 30th.
    fn may(day: i64) -> i64 {
        19_477 + day
    }

    #[test]
    fn a_question_names_its_span_back_from_when_it_is_asked() {
        let asked = may(30) * DAY + 12 * 3_600;
        let days = |q: &str| span(q, asked).map(|(s, u)| (s / DAY - may(0), u / DAY - may(0)));
        assert_eq!(days("What did I do two weeks ago?"), Some((12, 21)));
        assert_eq!(
            days("How many days ago did I meet Emma? 10 days ago"),
            Some((18, 23))
        );
        assert_eq!(days("Who did I see last Tuesday?"), Some((22, 25)));
        assert_eq!(days("Who did I see last Saturday?"), Some((26, 29)));
        assert_eq!(days("What did I fix the past weekend?"), Some((25, 30)));
        assert_eq!(
            days("What did I cook a couple of days ago?"),
            Some((26, 31))
        );
        assert_eq!(days("What did I buy four weeks ago?"), Some((-2, 7)));
        assert_eq!(days("What was the airline on Valentine's day?"), None);
    }
}
