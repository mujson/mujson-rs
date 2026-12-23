//! Prints every reading of scores, in the form of the program of the formal model
//! (`spec/formal/README.md`). `tools/route-model` compares the two.
//!
//! Standard input holds, for each score, a line `LENGTH NAME` and LENGTH bytes of MuJSON. The
//! answer is `NAME refused CODES`, or `NAME accepted READINGS` and one line for each reading.
use mujson_core::{ChoiceKind, Edge, Reading, RouteCut, RouteModel, RouteSwitch};
use std::fmt::Write as _;
use std::io::{self, BufRead, Read as _, Write as _};

fn cut(at: RouteCut) -> String {
    format!("{}@{}", at.measure, at.offset)
}

fn events(model: &RouteModel, reading: &Reading) -> String {
    let mut out = String::new();
    let mut visits = reading.visits().iter().enumerate().peekable();
    let mut visit = |out: &mut String, before: usize| {
        while let Some((_, v)) = visits.next_if(|&(i, _)| i < before) {
            write!(
                out,
                " V{}:{}-{}#{}~{}",
                v.measure, v.from, v.to, v.ordinal, v.navigation_round
            )
            .unwrap();
            for pass in &v.repeats {
                let r = &model.repeats()[pass.repeat];
                write!(
                    out,
                    " {}-{}:{}/{}",
                    r.first, r.last, pass.printed, pass.counted
                )
                .unwrap();
            }
        }
    };
    for t in reading.transitions() {
        visit(&mut out, t.after_visit);
        match t.edge {
            Edge::Jump(i) => {
                let j = &model.jumps()[i];
                let to = j.to.map_or("end".into(), cut);
                write!(out, " J{}>{to}", cut(j.from)).unwrap();
            }
            Edge::RepeatBack(i) => {
                let r = &model.repeats()[i];
                write!(out, " B{}-{}", r.first, r.last).unwrap();
            }
            Edge::EndingSkip { repeat, ending } => {
                let r = &model.repeats()[repeat];
                write!(out, " S{}-{}/{}", r.first, r.last, r.endings[ending].first).unwrap();
            }
        }
    }
    visit(&mut out, usize::MAX);
    out
}

fn name(model: &RouteModel, switches: &[RouteSwitch]) -> String {
    let mut words: Vec<_> = switches
        .iter()
        .map(|switch| match switch.kind {
            ChoiceKind::OptionalJump(i) => format!("+{}", cut(model.jumps()[i].from)),
            ChoiceKind::OptionalRepeat(i) | ChoiceKind::OpenRepeat(i) => {
                let r = &model.repeats()[i];
                format!("+{}-{}={}", r.first, r.last, switch.rounds.unwrap())
            }
            _ => unreachable!("route choice"),
        })
        .collect();
    words.sort();
    if words.is_empty() {
        "printed".into()
    } else {
        words.concat()
    }
}

fn read(id: &str, bytes: &[u8]) -> String {
    match mujson_core::read(bytes) {
        Err(refusal) => {
            let codes: Vec<_> = refusal.diagnostics.iter().map(|row| row.code).collect();
            format!("{id} refused {}\n", codes.join(","))
        }
        Ok(read) => {
            let model = read.score.routes();
            let mut rows = vec![format!("printed{}", events(model, model.printed()))];
            rows.extend(
                model
                    .alternative_routes()
                    .map(|(switches, reading)| name(model, switches) + &events(model, reading)),
            );
            rows.sort();
            let mut out = format!("{id} accepted {}\n", rows.len());
            for row in rows {
                writeln!(out, "{id} | {row}").unwrap();
            }
            out
        }
    }
}

fn main() {
    let (mut input, mut output) = (io::stdin().lock(), io::BufWriter::new(io::stdout().lock()));
    let mut line = String::new();
    while input.read_line(&mut line).unwrap() > 0 {
        let mut words = line.split_whitespace();
        let (length, name) = (words.next().unwrap(), words.next().unwrap());
        let mut bytes = vec![0; length.parse().unwrap()];
        input.read_exact(&mut bytes).unwrap();
        output.write_all(read(name, &bytes).as_bytes()).unwrap();
        line.clear();
    }
}
