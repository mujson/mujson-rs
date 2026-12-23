//! Derive values the file does not write: one content rule and one
//! presentation rule.
//!
//! ```text
//! cargo run -p mujson-core --example derive
//! ```
use mujson_core::{read, DerivationRule};

fn main() {
    let bytes = include_bytes!("data/two-measures.mujson");
    let score = read(bytes).expect("the example score is valid").score;

    // Content: the number of each measure (`measure_number`).
    // Presentation: the stem direction of each note (`stem_direction`).
    // A rule reports every target it applies to, also those whose value the
    // file writes explicitly (here the stem of n1); a written value takes
    // precedence over the derived one.
    for rule in [DerivationRule::MeasureNumber, DerivationRule::StemDirection] {
        println!("{}:", rule.name());
        for prediction in score.derive(rule) {
            println!(
                "  {}",
                serde_json::to_string(&prediction).expect("predictions serialize")
            );
        }
    }
}
