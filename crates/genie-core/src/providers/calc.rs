//! Inline calculator and unit conversion, via fend.

use std::time::{Duration, Instant};

use crate::{Action, Icon, Item, Provider, Query, Tier};

#[derive(Default)]
pub struct Calc {
    context: fend_core::Context,
}

/// Interrupts a calculation that runs past its deadline, so a pathological input never stalls typing.
struct Deadline(Instant);

impl fend_core::Interrupt for Deadline {
    fn should_interrupt(&self) -> bool {
        Instant::now() >= self.0
    }
}

const BUDGET: Duration = Duration::from_millis(30);

impl Calc {
    /// The result for `input`, if it is a calculation worth showing, and whether it is approximate.
    pub fn evaluate(&self, input: &str) -> Option<(String, bool)> {
        // Plain words ("safari", "pi") are app searches, not sums.
        if !input.bytes().any(|b| b.is_ascii_digit()) {
            return None;
        }
        let deadline = Deadline(Instant::now() + BUDGET);
        let result = fend_core::evaluate_preview_with_interrupt(input, &self.context, &deadline);
        let main = result.get_main_result().trim();
        let (main, approx) = match main.strip_prefix("approx. ") {
            Some(rest) => (rest, true),
            None => (main, false),
        };
        let same = main.chars().filter(|c| !c.is_whitespace()).eq(input.chars().filter(|c| !c.is_whitespace()));
        (!main.is_empty() && !same).then(|| (main.to_owned(), approx))
    }
}

impl Provider for Calc {
    fn name(&self) -> &'static str {
        "calc"
    }

    fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>) {
        let input = query.text.strip_prefix('=').unwrap_or(query.text).trim();
        let Some((result, approx)) = self.evaluate(input) else { return };
        out.push(Item {
            id: "calc".into(),
            title: if approx { format!("≈ {result}") } else { result.clone() },
            subtitle: format!("{input}  ·  ↩ to copy"),
            section: "Calculator".into(),
            action: Action::Copy(result),
            icon: calculator_icon(),
            tier: Tier::Intent,
            score: 0,
        });
    }
}

/// Calculator.app's icon, as Spotlight shows for sums.
fn calculator_icon() -> Icon {
    const CALCULATOR: &str = "/System/Applications/Calculator.app";
    if std::path::Path::new(CALCULATOR).exists() { Icon::File(CALCULATOR.into()) } else { Icon::Symbol("calc") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_sums_and_units() {
        let calc = Calc::default();
        assert_eq!(calc.evaluate("2+2"), Some(("4".into(), false)));
        assert_eq!(calc.evaluate("10% of 250"), Some(("25".into(), false)));
        let (miles, approx) = calc.evaluate("5 km to mi").unwrap();
        assert!(approx && miles.starts_with("3.10") && miles.ends_with(" mi"), "{miles}");
    }

    /// The examples the README promises.
    #[test]
    fn readme_examples() {
        let calc = Calc::default();
        for input in ["15% of 80", "5 km to mi", "2 hours 30 minutes in minutes"] {
            let result = calc.evaluate(input);
            assert!(result.is_some(), "{input} → {result:?}");
        }
        assert_eq!(calc.evaluate("15% of 80").unwrap().0, "12");
    }

    #[test]
    fn ignores_words_and_echoes() {
        let calc = Calc::default();
        assert_eq!(calc.evaluate("safari"), None);
        assert_eq!(calc.evaluate("42"), None);
        assert_eq!(calc.evaluate("2+"), None);
    }
}
