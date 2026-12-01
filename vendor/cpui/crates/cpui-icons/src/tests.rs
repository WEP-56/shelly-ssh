use super::{GRID, IconName, Shape};

#[cfg(feature = "std")]
#[test]
fn every_icon_has_shapes_inside_the_grid() {
    for &icon in IconName::ALL {
        let shapes = icon.shapes();
        assert!(!shapes.is_empty(), "{icon:?} has no shapes");
        for shape in &shapes {
            let points = match *shape {
                Shape::Line { from, to } => [from, to, from, to, from],
                Shape::Circle { center, radius } => [
                    (center.0 - radius, center.1 - radius),
                    (center.0 + radius, center.1 + radius),
                    center,
                    center,
                    center,
                ],
                Shape::Arc {
                    center,
                    radius,
                    start,
                    end,
                } => {
                    // The ends, the middle and the quarter points of the arc as drawn.
                    let at = |t: f32| {
                        let angle = (start + (end - start) * t).to_radians();
                        (
                            center.0 + radius * angle.cos(),
                            center.1 + radius * angle.sin(),
                        )
                    };
                    [at(0.0), at(0.25), at(0.5), at(0.75), at(1.0)]
                }
            };
            for (x, y) in points {
                assert!(
                    (0.0..=GRID).contains(&x) && (0.0..=GRID).contains(&y),
                    "{icon:?} leaves the grid"
                );
            }
        }
    }
}

#[test]
fn arcs_run_clockwise() {
    for &icon in IconName::ALL {
        for shape in &icon.shapes() {
            if let Shape::Arc { start, end, .. } = *shape {
                assert!(end > start, "{icon:?} has an arc from {start} to {end}");
            }
        }
    }
}

#[test]
fn names_and_keywords_are_unique_and_present() {
    for (i, &icon) in IconName::ALL.iter().enumerate() {
        assert!(!icon.keywords().is_empty(), "{icon:?} has no keywords");
        assert!(
            IconName::ALL[..i].iter().all(|other| other.name() != icon.name()),
            "{icon:?} is listed twice"
        );
    }
}

#[cfg(feature = "std")]
#[test]
fn svg_has_one_element_per_shape() {
    for &icon in IconName::ALL {
        let svg = icon.to_svg();
        let elements = svg.matches("<line").count()
            + svg.matches("<circle").count()
            + svg.matches("<path").count();
        assert_eq!(elements, icon.shapes().len(), "{icon:?}");
        assert!(svg.ends_with("</svg>"));
    }
}
