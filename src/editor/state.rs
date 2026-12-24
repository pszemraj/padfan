//! What the curve editor is showing, independent of its window.
//!
//! The table's text and the curve are separate because typing passes through values
//! that no curve can have.

use std::cmp::Ordering;

use super::{GRAPH, ROWS, SPEED, TEMPERATURE};
use crate::curve::Point;
use crate::graph::Graph;
use crate::settings::{ORDER, out_of_order, parse_rpm, parse_temperature};

/// What is typed in one table row: a temperature and a speed.
type Row = [String; 2];

/// The first value that keeps the table from describing a curve.
pub(super) struct Invalid {
    pub(super) row: usize,
    pub(super) column: usize,
    pub(super) message: &'static str,
}

/// The curve being edited and the table's text.
pub(super) struct State {
    /// A valid curve, which is the table's own unless the table is invalid.
    pub(super) points: Vec<Point>,
    /// The table's text, with one row for each point.
    pub(super) rows: Vec<Row>,
    /// Tells the current points apart, whatever their row or values.
    ids: Vec<usize>,
    /// The ID of the point each row of controls last showed.
    shown: [Option<usize>; ROWS],
    pub(super) error: Option<Invalid>,
    pub(super) graph: Graph,
    pub(super) selected: Option<usize>,
    /// The point shown in the first row of controls.
    pub(super) first: usize,
    /// Mouse-wheel movement smaller than one row.
    pub(super) wheel: i32,
    pub(super) dragging: bool,
    pub(super) saving: bool,
}

impl State {
    /// Creates a placeholder for use before a curve is opened.
    ///
    /// # Returns
    ///
    /// A state without points.
    pub(super) const fn empty() -> Self {
        Self {
            points: Vec::new(),
            rows: Vec::new(),
            ids: Vec::new(),
            shown: [None; ROWS],
            error: None,
            graph: Graph::empty(),
            selected: None,
            first: 0,
            wheel: 0,
            dragging: false,
            saving: false,
        }
    }

    /// Starts editing a valid curve, discarding any earlier edits.
    pub(super) fn open(&mut self, points: &[Point]) {
        *self = Self {
            points: points.to_vec(),
            rows: points.iter().copied().map(row).collect(),
            ids: (0..points.len()).collect(),
            graph: Graph::new(GRAPH, points),
            ..Self::empty()
        };
    }

    /// Notes which points the table's controls now show.
    ///
    /// # Returns
    ///
    /// For each row of controls, whether it showed another point, or none, until now.
    ///
    /// # Panics
    ///
    /// The array has one entry for each row of controls, so indexing always succeeds.
    pub(super) fn show(&mut self) -> [bool; ROWS] {
        std::array::from_fn(|row| {
            let id = self.ids.get(self.first + row).copied();
            std::mem::replace(&mut self.shown[row], id) != id
        })
    }

    /// Validates the table after its text changed, and updates the curve from it.
    ///
    /// # Panics
    ///
    /// Every row has a speed, so indexing it always succeeds.
    pub(super) fn check(&mut self) {
        match validate(&self.rows) {
            Ok(points) => {
                self.points = points;
                self.error = None;
            }
            Err(error) => {
                // Speeds don't depend on other values, so valid ones still apply.
                for (point, row) in self.points.iter_mut().zip(&self.rows) {
                    if let Ok(rpm) = parse_rpm(&row[SPEED]) {
                        point.1 = rpm;
                    }
                }
                self.error = Some(error);
            }
        }
        // Rescaling during a drag would move the point away from the mouse.
        if !self.dragging {
            self.graph = Graph::new(GRAPH, &self.points);
        }
    }

    /// Changes the curve without typing, keeping any input the table has yet to accept.
    ///
    /// `change` may move, add or remove one point, and must leave the curve valid.
    pub(super) fn edit(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.points.clone();
        change(self);
        if self.points != before {
            carry(&mut self.rows, &mut self.ids, &before, &self.points);
            self.check();
        }
        if let Some(selected) = self.selected {
            self.first = self
                .first
                .clamp((selected + 1).saturating_sub(ROWS), selected);
        }
        self.first = self.first.min(self.rows.len().saturating_sub(ROWS));
    }

    /// Steps one field's value, or leaves it alone while its text is not accepted.
    ///
    /// # Arguments
    ///
    /// * `index` - The point to change.
    /// * `column` - `TEMPERATURE` or `SPEED`.
    /// * `up` - Whether to raise the value instead of lowering it.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds.
    pub(super) fn nudge(&mut self, index: usize, column: usize, up: bool) {
        let ([celsius, rpm], point) = (&self.rows[index], self.points[index]);
        if column == TEMPERATURE && parse_temperature(celsius) == Ok(point.0) {
            Graph::nudge_temperature(&mut self.points, index, up);
        } else if column == SPEED && parse_rpm(rpm) == Ok(point.1) {
            Graph::nudge_speed(&mut self.points, index, up);
        }
    }

    /// Removes the point at `index`, unless only the required two are left.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds.
    pub(super) fn remove(&mut self, index: usize) {
        if self.points.len() > 2 {
            self.points.remove(index);
            self.selected = None;
        }
    }
}

fn row((celsius, rpm): Point) -> Row {
    [celsius.to_string(), rpm.to_string()]
}

/// Repeats in the table a curve edit that moved, added or removed one point.
fn carry(rows: &mut Vec<Row>, ids: &mut Vec<usize>, before: &[Point], after: &[Point]) {
    let Some(index) = (0..before.len().max(after.len())).find(|&i| before.get(i) != after.get(i))
    else {
        return;
    };
    match after.len().cmp(&before.len()) {
        Ordering::Greater => {
            rows.insert(index, row(after[index]));
            ids.insert(index, ids.iter().max().map_or(0, |id| id + 1));
        }
        Ordering::Less => {
            rows.remove(index);
            ids.remove(index);
        }
        Ordering::Equal => {
            // The other value in this row may be input that is not accepted yet.
            let [celsius, rpm] = row(after[index]);
            if after[index].0 != before[index].0 {
                rows[index][TEMPERATURE] = celsius;
            }
            if after[index].1 != before[index].1 {
                rows[index][SPEED] = rpm;
            }
        }
    }
}

/// Validates the whole table, locating the first value that needs correcting.
fn validate(rows: &[Row]) -> Result<Vec<Point>, Invalid> {
    let mut points = Vec::with_capacity(rows.len());
    for (row, [celsius, rpm]) in rows.iter().enumerate() {
        let invalid = |column| {
            move |message| Invalid {
                row,
                column,
                message,
            }
        };
        points.push((
            parse_temperature(celsius).map_err(invalid(TEMPERATURE))?,
            parse_rpm(rpm).map_err(invalid(SPEED))?,
        ));
    }
    match out_of_order(&points) {
        Some(row) => Err(Invalid {
            row,
            column: TEMPERATURE,
            message: ORDER,
        }),
        None => Ok(points),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enter(state: &mut State, row: usize, column: usize, text: &str) {
        // Each keystroke is validated, so "9" is briefly accepted on the way to "95".
        for end in 0..=text.len() {
            state.rows[row][column] = text[..end].into();
            state.check();
        }
    }

    #[test]
    fn edits_elsewhere_keep_input_the_table_has_not_accepted() {
        let pending = || {
            let mut state = State::empty();
            state.open(&[(40.0, 1000), (90.0, 2200), (100.0, 2200)]);
            enter(&mut state, 0, TEMPERATURE, "95");
            enter(&mut state, 0, SPEED, "1400");
            assert_eq!(state.error.as_ref().map(|error| error.message), Some(ORDER));
            assert_eq!(state.points[0].1, 1400);
            state
        };

        // Moving, adding or nudging another point changes only that point's row.
        let mut state = pending();
        state.edit(|state| state.points[1].1 = 2000);
        state.edit(|state| state.points.insert(2, (95.0, 2100)));
        state.edit(|state| state.nudge(3, SPEED, false));
        let expected = [
            ["95", "1400"],
            ["90", "2000"],
            ["95", "2100"],
            ["100", "2150"],
        ];
        assert_eq!(state.rows, expected);
        assert!(state.error.is_some());

        // The table takes effect as soon as every value in it is valid.
        let mut state = pending();
        state.edit(|state| state.points[1].0 = 97.0);
        assert!(state.error.is_none());
        assert_eq!(state.points, [(95.0, 1400), (97.0, 2200), (100.0, 2200)]);
        let mut state = pending();
        state.edit(|state| state.remove(1));
        assert!(state.error.is_none());
        assert_eq!(state.points, [(95.0, 1400), (100.0, 2200)]);

        // Arrow keys skip a value that is not accepted, but not its neighbour.
        let mut state = pending();
        state.edit(|state| state.nudge(0, TEMPERATURE, true));
        state.edit(|state| state.nudge(0, SPEED, true));
        assert_eq!(state.rows[0], ["95", "1450"]);
        enter(&mut state, 1, SPEED, "");
        state.edit(|state| state.nudge(1, SPEED, true));
        assert_eq!(state.rows[1], ["90", ""]);
    }

    #[test]
    fn controls_report_only_the_rows_that_moved_to_another_point() {
        let mut state = State::empty();
        // All speeds are equal, so only a point's identity can tell the rows apart.
        let points: Vec<Point> = (0..ROWS).map(|i| (40.0 + 5.0 * i as f64, 1500)).collect();
        let from = |first| std::array::from_fn(|row| row >= first);
        state.open(&points);
        assert_eq!(state.show(), from(0));
        assert_eq!(state.show(), from(ROWS));
        state.edit(|state| state.points[2] = (51.0, 1600));
        assert_eq!(state.show(), from(ROWS));
        state.edit(|state| state.points.insert(3, (52.0, 1500)));
        assert_eq!(state.show(), from(3));
        state.edit(|state| state.remove(5));
        assert_eq!(state.show(), from(5));
        state.edit(|state| state.points.push((100.0, 1500)));
        assert_eq!(state.show(), from(ROWS));
        state.first = 1;
        assert_eq!(state.show(), from(0));
        state.open(&points);
        assert_eq!(state.show(), from(0));
    }
}
