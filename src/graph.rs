//! The temperature/RPM graph: its scales, point editing and appearance.

use crate::curve::{Point, exact, interpolate};
use crate::paint::{Align, Area, Canvas, Style};
use crate::theme::Palette;

const RPM: (f64, f64) = (500.0, 2700.0);
const LEFT_LABELS: f32 = 40.0;
const BOTTOM_LABELS: f32 = 20.0;
const HANDLE: f32 = 5.5;

/// Maps between a curve's values and positions within an area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Graph {
    plot: Area,
    temperatures: (f64, f64),
}

impl Graph {
    /// Creates a placeholder for use before a curve is loaded.
    ///
    /// # Returns
    ///
    /// A graph with no area.
    pub(crate) const fn empty() -> Self {
        Self {
            plot: Area::new(0.0, 0.0, 0.0, 0.0),
            temperatures: (30.0, 110.0),
        }
    }

    /// Fits a graph and its axis labels inside an area.
    ///
    /// # Arguments
    ///
    /// * `area` - Space for the plot and labels.
    /// * `points` - The curve whose temperatures the graph must span.
    ///
    /// # Returns
    ///
    /// A graph spanning 30–110°C, or 0–125°C if any point lies outside that range.
    pub(crate) fn new(area: Area, points: &[Point]) -> Self {
        let common = points
            .iter()
            .all(|(celsius, _)| (30.0..=110.0).contains(celsius));
        Self {
            plot: Area::new(
                area.x + LEFT_LABELS,
                area.y + 10.0,
                area.width - LEFT_LABELS - 12.0,
                area.height - BOTTOM_LABELS - 18.0,
            ),
            temperatures: if common { (30.0, 110.0) } else { (0.0, 125.0) },
        }
    }

    fn x(&self, celsius: f64) -> f32 {
        let (low, high) = self.temperatures;
        self.plot.x + ((celsius - low) / (high - low)) as f32 * self.plot.width
    }

    fn y(&self, rpm: f64) -> f32 {
        self.plot.y + ((RPM.1 - rpm) / (RPM.1 - RPM.0)) as f32 * self.plot.height
    }

    /// Converts a position to the nearest whole degree and 50-RPM step on the graph.
    fn value(&self, x: f32, y: f32) -> Point {
        let (low, high) = self.temperatures;
        let across = f64::from((x - self.plot.x) / self.plot.width);
        let down = f64::from((y - self.plot.y) / self.plot.height);
        let celsius = (low + across * (high - low)).round();
        let rpm = ((RPM.1 - down * (RPM.1 - RPM.0)) / 50.0).round() * 50.0;
        (
            celsius.clamp(low.max(1.0), high),
            rpm.clamp(RPM.0, RPM.1) as u16,
        )
    }

    /// Finds the point under the mouse.
    ///
    /// # Arguments
    ///
    /// * `points` - The curve shown on this graph.
    /// * `x`, `y` - The mouse position.
    ///
    /// # Returns
    ///
    /// The index of the closest point within 12 units of the mouse, if any.
    ///
    /// # Panics
    ///
    /// Indexes come from the bounds of `points`, so lookups always succeed.
    pub(crate) fn hit(&self, points: &[Point], x: f32, y: f32) -> Option<usize> {
        let distance =
            |&(celsius, rpm): &Point| (self.x(celsius) - x).hypot(self.y(f64::from(rpm)) - y);
        (0..points.len())
            .min_by(|&a, &b| distance(&points[a]).total_cmp(&distance(&points[b])))
            .filter(|&index| distance(&points[index]) <= 12.0)
    }

    /// Moves point `index` toward a mouse position without passing its neighbours.
    ///
    /// # Arguments
    ///
    /// * `points` - A valid curve, updated in place and still valid afterwards.
    /// * `index` - The point to move.
    /// * `x`, `y` - The mouse position.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds.
    pub(crate) fn drag(&self, points: &mut [Point], index: usize, x: f32, y: f32) {
        let (celsius, rpm) = self.value(x, y);
        points[index].1 = rpm;
        let (low, high) = room(points, index, self.temperatures);
        // Neighbours typed less than two degrees apart leave no whole degree between them.
        if low <= high {
            points[index].0 = celsius.clamp(low, high);
        }
    }

    /// Moves point `index` to the next whole degree, if its neighbours leave room.
    ///
    /// # Arguments
    ///
    /// * `points` - A valid curve, updated in place and still valid afterwards.
    /// * `index` - The point to move.
    /// * `up` - Whether to raise the temperature instead of lowering it.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds.
    pub(crate) fn nudge_temperature(points: &mut [Point], index: usize, up: bool) {
        let celsius = points[index].0;
        let target = if up {
            celsius.floor() + 1.0
        } else {
            celsius.ceil() - 1.0
        };
        let (low, high) = room(points, index, (1.0, 125.0));
        if (low..=high).contains(&target) {
            points[index].0 = target;
        }
    }

    /// Moves point `index` to the next multiple of 50 RPM within the supported range.
    ///
    /// # Arguments
    ///
    /// * `points` - A valid curve, updated in place and still valid afterwards.
    /// * `index` - The point to change.
    /// * `up` - Whether to raise the speed instead of lowering it.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds.
    pub(crate) fn nudge_speed(points: &mut [Point], index: usize, up: bool) {
        let rpm = points[index].1;
        let target = if up {
            rpm / 50 * 50 + 50
        } else {
            rpm.saturating_sub(1) / 50 * 50
        };
        points[index].1 = target.clamp(RPM.0 as u16, RPM.1 as u16);
    }

    /// Adds a point at a mouse position within the plot.
    ///
    /// # Arguments
    ///
    /// * `points` - A valid curve, updated in place and still valid afterwards.
    /// * `x`, `y` - The mouse position.
    ///
    /// # Returns
    ///
    /// The new point's index, or `None` outside the plot or on an existing temperature.
    pub(crate) fn insert(&self, points: &mut Vec<Point>, x: f32, y: f32) -> Option<usize> {
        if !self.plot.contains(x, y) {
            return None;
        }
        let point = self.value(x, y);
        let index = points.partition_point(|(celsius, _)| *celsius < point.0);
        if points
            .get(index)
            .is_some_and(|(celsius, _)| *celsius == point.0)
        {
            return None;
        }
        points.insert(index, point);
        Some(index)
    }

    /// Adds a point on the curve's line, near the middle of the widest temperature gap
    /// that has room for a whole degree.
    ///
    /// Speeds are whole numbers, so the point can be up to 1 RPM off the line. That is
    /// enough to round a nearby demand differently, so this picks the whole degree closest
    /// to the middle that leaves the demand for every sensor reading unchanged. If there is
    /// none, it picks the middle.
    ///
    /// `points` is a valid curve, updated in place and still valid afterwards.
    ///
    /// # Returns
    ///
    /// The new point's index, or `None` if no gap has room for a whole degree.
    ///
    /// # Panics
    ///
    /// Each window holds exactly two points, so indexing always succeeds.
    pub(crate) fn split(points: &mut Vec<Point>) -> Option<usize> {
        let (index, low, middle, high) = points
            .windows(2)
            .enumerate()
            .filter_map(|(index, pair)| {
                let (low, high) = (pair[0].0, pair[1].0);
                // If any whole degree lies between two points, this one does.
                let middle = f64::midpoint(low, high).round();
                (low < middle && middle < high).then_some((index + 1, low, middle, high))
            })
            .max_by(|a, b| (a.3 - a.1).total_cmp(&(b.3 - b.1)))?;
        let mut degrees: Vec<f64> = (1..=125)
            .map(f64::from)
            .filter(|&celsius| low < celsius && celsius < high)
            .collect();
        degrees.sort_by(|a, b| (a - middle).abs().total_cmp(&(b - middle).abs()));
        let with = |point| {
            let mut points = points.clone();
            points.insert(index, point);
            points
        };
        let before = demands(points);
        *points = degrees
            .into_iter()
            .flat_map(|celsius| {
                let rpm = exact(points, celsius);
                [rpm.round(), rpm.floor(), rpm.ceil()].map(|rpm| with((celsius, rpm as u16)))
            })
            .find(|points| demands(points) == before)
            .unwrap_or_else(|| with((middle, exact(points, middle).round() as u16)));
        Some(index)
    }

    /// Draws the axes and curve.
    ///
    /// # Arguments
    ///
    /// * `canvas` - The frame to draw on.
    /// * `palette` - Colors of the current theme.
    /// * `points` - A valid curve.
    /// * `mark` - What to emphasize on the curve.
    ///
    /// # Panics
    ///
    /// Panics if `points` is empty, which no valid curve is.
    pub(crate) fn draw(
        &self,
        canvas: &mut Canvas,
        palette: &Palette,
        points: &[Point],
        mark: Mark,
    ) {
        let (plot, (low, high)) = (self.plot, self.temperatures);
        let (right, bottom) = (plot.x + plot.width, plot.y + plot.height);
        let label = |align| Style {
            size: 11.0,
            bold: false,
            color: palette.muted,
            align,
        };
        for rpm in (500..=2500).step_by(500) {
            let y = self.y(f64::from(rpm));
            canvas.line(&[(plot.x, y), (right, y)], 1.0, palette.grid, 255);
            let area = Area::new(plot.x - LEFT_LABELS, y - 8.0, LEFT_LABELS - 8.0, 16.0);
            canvas.text(rpm.to_string(), area, label(Align::Right));
        }
        for celsius in (0..=120).step_by(20) {
            let value = f64::from(celsius);
            if (low..=high).contains(&value) {
                let x = self.x(value);
                canvas.line(&[(x, plot.y), (x, bottom)], 1.0, palette.grid, 255);
                let area = Area::new(x - 24.0, bottom + 4.0, 48.0, 16.0);
                canvas.text(format!("{celsius}°"), area, label(Align::Center));
            }
        }

        // Demand is flat beyond the first and last points.
        let mut line = vec![(plot.x, self.y(f64::from(points[0].1)))];
        line.extend(
            points
                .iter()
                .map(|&(celsius, rpm)| (self.x(celsius), self.y(f64::from(rpm)))),
        );
        line.push((right, line[line.len() - 1].1));
        canvas.fade_below(&line, bottom, palette.accent);
        canvas.line(&line, 2.5, palette.accent, 255);

        match mark {
            Mark::Handles(selected) => {
                for (index, &(x, y)) in line[1..=points.len()].iter().enumerate() {
                    if selected == Some(index) {
                        canvas.circle(x, y, HANDLE + 4.0, palette.accent);
                        canvas.circle(x, y, HANDLE + 1.5, palette.card);
                        canvas.circle(x, y, HANDLE - 1.0, palette.accent);
                    } else {
                        canvas.circle(x, y, HANDLE + 1.0, palette.accent);
                        canvas.circle(x, y, HANDLE - 1.5, palette.card);
                    }
                }
            }
            Mark::Reading(Some(celsius)) => {
                let x = self.x(f64::from(celsius).clamp(low, high));
                let y = self.y(f64::from(interpolate(points, f64::from(celsius))));
                canvas.line(&[(x, plot.y), (x, bottom)], 1.5, palette.text, 110);
                canvas.circle(x, y, HANDLE + 2.5, palette.card);
                canvas.circle(x, y, HANDLE + 0.5, palette.text);
            }
            Mark::Reading(None) => {}
        }
    }
}

/// Lists a valid curve's demand for every whole degree the CPU sensor can report.
fn demands(points: &[Point]) -> Vec<u16> {
    (1..=125)
        .map(|celsius| interpolate(points, f64::from(celsius)))
        .collect()
}

/// Finds the whole degrees between a point's neighbours, or up to `limits` at the ends.
fn room(points: &[Point], index: usize, limits: (f64, f64)) -> (f64, f64) {
    let low = index.checked_sub(1).map_or(limits.0.max(1.0), |previous| {
        (points[previous].0 + 1.0).floor()
    });
    let high = points
        .get(index + 1)
        .map_or(limits.1, |next| (next.0 - 1.0).ceil());
    (low, high)
}

/// What a graph emphasizes on its curve.
#[derive(Clone, Copy)]
pub(crate) enum Mark {
    /// Every editable point, with one optionally selected.
    Handles(Option<usize>),
    /// The current CPU temperature, if known.
    Reading(Option<i32>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::Curve;
    use crate::settings::{format_points, parse_points};

    const AREA: Area = Area::new(16.0, 16.0, 480.0, 300.0);

    fn at(graph: &Graph, (celsius, rpm): Point) -> (f32, f32) {
        (graph.x(celsius), graph.y(f64::from(rpm)))
    }

    #[test]
    fn every_grid_value_survives_a_round_trip_through_the_screen() {
        for points in [
            &[(40.0, 1000), (90.0, 2200)][..],
            &[(1.0, 500), (125.0, 2700)],
        ] {
            let graph = Graph::new(AREA, points);
            for celsius in points[0].0 as i32..=points[1].0 as i32 {
                for rpm in (500..=2700).step_by(50) {
                    let point = (f64::from(celsius), rpm);
                    let (x, y) = at(&graph, point);
                    assert_eq!(graph.value(x, y), point);
                }
            }
        }
    }

    #[test]
    fn dragging_stops_at_neighbours_and_axis_limits() {
        let start = vec![(40.0, 1000), (60.0, 1500), (90.0, 2200)];
        let graph = Graph::new(AREA, &start);
        for (index, target, expected) in [
            (1, (75.0, 1800), (75.0, 1800)),
            (1, (20.0, 1500), (41.0, 1500)),
            (1, (109.0, 1500), (89.0, 1500)),
            (0, (-500.0, 1000), (30.0, 1000)),
            (2, (900.0, 2200), (110.0, 2200)),
        ] {
            let mut points = start.clone();
            let (x, y) = at(&graph, target);
            graph.drag(&mut points, index, x, y);
            assert_eq!(points[index], expected);
        }
        let mut points = start.clone();
        graph.drag(&mut points, 1, graph.x(60.0), -5000.0);
        assert_eq!(points[1], (60.0, 2700));
        graph.drag(&mut points, 1, graph.x(60.0), 5000.0);
        assert_eq!(points[1], (60.0, 500));
    }

    #[test]
    fn fractional_neighbours_stay_strictly_ordered() {
        let mut points = vec![(40.5, 1000), (41.0, 1500), (41.5, 2200)];
        let graph = Graph::new(AREA, &points);
        graph.drag(&mut points, 1, graph.x(80.0), graph.y(2000.0));
        assert_eq!(points, [(40.5, 1000), (41.0, 2000), (41.5, 2200)]);
        let mut points = vec![(40.5, 1000), (50.0, 1500), (60.5, 2200)];
        graph.drag(&mut points, 1, graph.x(30.0), graph.y(1500.0));
        assert_eq!(points[1].0, 41.0);
        graph.drag(&mut points, 1, graph.x(110.0), graph.y(1500.0));
        assert_eq!(points[1].0, 60.0);
    }

    #[test]
    fn inserting_keeps_order_and_rejects_duplicates_and_outside_clicks() {
        let mut points = Curve::Medium.points().to_vec();
        let graph = Graph::new(AREA, &points);
        let (x, y) = at(&graph, (70.0, 1200));
        assert_eq!(graph.insert(&mut points, x, y), Some(1));
        assert_eq!(points[1], (70.0, 1200));
        assert_eq!(graph.insert(&mut points, x, y), None);
        assert_eq!(graph.insert(&mut points, AREA.x, AREA.y), None);
        assert_eq!(points.len(), 4);
        assert_eq!(graph.hit(&points, x + 5.0, y - 5.0), Some(1));
        assert_eq!(graph.hit(&points, x + 40.0, y - 40.0), None);
    }

    #[test]
    fn splitting_fills_the_widest_gap_without_changing_the_curve() {
        for (start, index, added) in [
            (Curve::Medium.points(), 1, (65.0, 1600)),
            // The new speed lies between two demands: 1025 RPM would round to 1050.
            (&[(40.0, 1000), (50.0, 1050)], 1, (45.0, 1025)),
            // At 73 °C, the line lies between 1558 and 1559 RPM. Either would change a demand.
            (&[(40.0, 1000), (105.0, 2100)], 1, (74.0, 1575)),
            // The widest gap holds no whole degree, but the first one does.
            (
                &[(40.75, 1000), (41.25, 1500), (41.9, 2000)],
                1,
                (41.0, 1250),
            ),
        ] {
            let mut points = start.to_vec();
            assert_eq!(Graph::split(&mut points), Some(index));
            assert_eq!(points[index], added);
            assert_eq!(demands(&points), demands(start));
        }
        for low in (30..60).step_by(7) {
            for high in (70..=110).step_by(5) {
                for rpm in (500..=2700).step_by(50) {
                    let start = [(f64::from(low), 1000), (f64::from(high), rpm)];
                    let mut points = start.to_vec();
                    while points.len() < 5 {
                        Graph::split(&mut points);
                        assert_eq!(demands(&points), demands(&start), "{points:?}");
                    }
                }
            }
        }
        let mut full = vec![(40.0, 1000), (41.0, 1100), (41.5, 1200)];
        assert_eq!(Graph::split(&mut full), None);
        assert_eq!(full.len(), 3);
    }

    #[test]
    fn nudging_steps_to_round_values_and_stops_at_limits() {
        // Points 1 and 2 are one degree apart, so neither can move toward the other.
        let start = [(1.0, 500), (41.0, 1234), (42.0, 1500), (124.5, 2700)];
        for (index, up, expected) in [
            (0, false, (1.0, 500)),
            (0, true, (2.0, 550)),
            (1, false, (40.0, 1200)),
            (1, true, (41.0, 1250)),
            (2, false, (42.0, 1450)),
            (3, true, (125.0, 2700)),
            (3, false, (124.0, 2650)),
        ] {
            let mut points = start;
            Graph::nudge_temperature(&mut points, index, up);
            Graph::nudge_speed(&mut points, index, up);
            assert_eq!(points[index], expected);
        }
    }

    #[test]
    fn any_sequence_of_edits_still_saves_and_loads() {
        // A fixed multiplicative generator; the sequence is identical on every run.
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |limit: f32| {
            state = state
                .wrapping_mul(0x5851_f42d_4c95_7f2d)
                .wrapping_add(0x1405);
            (state >> 40) as f32 / (1u64 << 24) as f32 * limit
        };
        let mut points = parse_points("40.5:1000\n41:1100\n90:2200").unwrap();
        for step in 0..5000 {
            let graph = Graph::new(AREA, &points);
            let (x, y) = (next(560.0) - 20.0, next(360.0) - 20.0);
            if step % 3 == 0 && points.len() < 12 {
                graph.insert(&mut points, x, y);
            } else if step % 50 == 0 && points.len() < 20 {
                Graph::split(&mut points);
            } else if step % 7 == 0 {
                let index = next(points.len() as f32) as usize % points.len();
                Graph::nudge_temperature(&mut points, index, step % 2 == 0);
                Graph::nudge_speed(&mut points, index, step % 4 < 2);
            } else {
                let index = next(points.len() as f32) as usize % points.len();
                graph.drag(&mut points, index, x, y);
            }
            assert_eq!(parse_points(&format_points(&points)).unwrap(), points);
        }
    }
}
