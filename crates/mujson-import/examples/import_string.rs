//! Import a MusicXML string and print the notices and the MuJSON score.
//!
//! ```text
//! cargo run -p mujson-import --example import_string
//! ```
use mujson_import::{import_musicxml_bytes_with_options, ImportOptions, SourceWithoutBeams};

const SOURCE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <work><work-title>Two bars</work-title></work>
  <part-list><score-part id="P1"><part-name>Violin</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>2</divisions>
        <time><beats>2</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type></note>
      <note><pitch><step>B</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type></note>
      <note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type></note>
    </measure>
    <measure number="2">
      <note><pitch><step>D</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>half</type></note>
      <barline location="right"><bar-style>light-heavy</bar-style></barline>
    </measure>
  </part>
</score-partwise>"#;

fn main() {
    // The source writes no beams; derive them instead of importing it unbeamed.
    let options = ImportOptions {
        source_without_beams: SourceWithoutBeams::Derive,
        ..ImportOptions::default()
    };
    match import_musicxml_bytes_with_options(SOURCE.as_bytes(), options) {
        Ok(imported) => {
            for notice in &imported.source_notices {
                eprintln!("{:?} {} {}", notice.severity, notice.code, notice.message);
            }
            for notice in &imported.core_notices {
                eprintln!("{:?} {} {}", notice.severity, notice.code, notice.kind);
            }
            let bytes = mujson_core::write(&imported.score);
            print!("{}", String::from_utf8(bytes).expect("MuJSON is UTF-8"));
        }
        Err(error) => {
            eprintln!("refused ({}):\n{error}", error.code());
            std::process::exit(2);
        }
    }
}
