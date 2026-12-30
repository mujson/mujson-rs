use mujson_core::{written_value_duration, Rational};
pub(crate) fn written_type(name: &str) -> Option<&'static str> {
    Some(match name {
        "maxima" => "maxima",
        "long" => "long",
        "breve" => "breve",
        "whole" => "1",
        "half" => "2",
        "quarter" => "4",
        "eighth" => "8",
        "16th" => "16",
        "32nd" => "32",
        "64th" => "64",
        "128th" => "128",
        "256th" => "256",
        "512th" => "512",
        "1024th" => "1024",
        _ => return None,
    })
}
pub(crate) fn value_and_dots(target: Rational) -> Option<(&'static str, u8)> {
    for kind in [
        "maxima", "long", "breve", "1", "2", "4", "8", "16", "32", "64", "128", "256", "512",
        "1024",
    ] {
        for dots in 0..=8 {
            if written_value_duration(kind, dots) == Some(target) {
                return Some((kind, dots));
            }
        }
    }
    None
}
