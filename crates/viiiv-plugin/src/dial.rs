use std::collections::BTreeMap;

use crate::{Direction, Slider, SlotValue, Text, UiKind, UiNode, node, unknown_input};

/// The slider moves by 0.01, which adds up to more digits than were meant.
const DIGITS: f64 = 10_000.0;

/// A number that the script sets for all lines and that a line can change.
pub struct Dial {
    pub slot: &'static str,
    /// Shows the value, since a slider does not.
    pub label: fn(f64) -> Text,
    pub min: f64,
    pub max: f64,
    pub usual: f64,
}

/// Those that somebody has set, by slot.
pub type DialValues = BTreeMap<String, f64>;

impl Dial {
    /// The value of the first of `levels` that has one, such as the line and then the script.
    pub fn value(&self, levels: &[&DialValues]) -> f64 {
        let set = levels.iter().find_map(|values| values.get(self.slot));
        self.fit(*set.unwrap_or(&self.usual))
    }

    pub fn nodes(&self, parent: &str, levels: &[&DialValues]) -> [UiNode; 3] {
        let row = format!("dial:{}", self.slot);
        let value = self.value(levels);
        let slider = UiKind::Slider(Slider {
            slot: self.slot.into(),
            value,
            fallback: self.value(levels.get(1..).unwrap_or_default()),
            min: self.min,
            max: self.max,
        });
        let label = UiKind::Text((self.label)(value));
        [
            node(&row, Some(parent), UiKind::Stack(Direction::Row)),
            node(&format!("label:{}", self.slot), Some(&row), label),
            node(self.slot, Some(&row), slider),
        ]
    }

    fn fit(&self, value: f64) -> f64 {
        if value.is_finite() {
            (value.clamp(self.min, self.max) * DIGITS).round() / DIGITS
        } else {
            self.usual
        }
    }
}

/// Whether `slot` is one of the dials, whose value is then changed.
pub fn turn(
    dials: &[Dial],
    slot: &str,
    value: &SlotValue,
    values: &mut DialValues,
) -> Result<bool, Text> {
    let Some(dial) = dials.iter().find(|dial| dial.slot == slot) else {
        return Ok(false);
    };
    match value {
        SlotValue::Unset => values.remove(slot),
        SlotValue::Number(value) => values.insert(slot.into(), dial.fit(*value)),
        _ => return Err(unknown_input(slot)),
    };
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEED: Dial = Dial {
        slot: "speed",
        label: |value| Text::Plain(value.to_string()),
        min: 0.5,
        max: 2.0,
        usual: 1.0,
    };

    #[test]
    fn a_line_goes_before_its_script_until_it_is_unset() {
        let mut line = DialValues::new();
        let script = DialValues::from([("speed".to_owned(), 1.5)]);
        assert_eq!(SPEED.value(&[]), 1.0);
        assert_eq!(SPEED.value(&[&line, &script]), 1.5);
        let number = SlotValue::Number(0.700_000_000_1);
        assert_eq!(turn(&[SPEED], "speed", &number, &mut line), Ok(true));
        assert_eq!(SPEED.value(&[&line, &script]), 0.7);
        let [_, _, slider] = SPEED.nodes("root", &[&line, &script]);
        assert!(matches!(slider.kind, UiKind::Slider(it) if it.value == 0.7 && it.fallback == 1.5));
        assert_eq!(
            turn(&[SPEED], "speed", &SlotValue::Unset, &mut line),
            Ok(true)
        );
        assert!(line.is_empty());
        assert_eq!(turn(&[SPEED], "other", &number, &mut line), Ok(false));
        assert!(turn(&[SPEED], "speed", &SlotValue::Boolean(true), &mut line).is_err());
    }

    #[test]
    fn a_value_never_leaves_its_range() {
        for (value, expected) in [(9.0, 2.0), (-1.0, 0.5), (f64::NAN, 1.0)] {
            let values = DialValues::from([("speed".to_owned(), value)]);
            assert_eq!(SPEED.value(&[&values]), expected);
        }
    }
}
