//! Whole mock interviews, start to report, with a scripted model.

use omarchly_core::practice::{progress, Interview, Kind, Setup, Step, Style};
use omarchly_core::prompts::find_personality;

/// Answers like a model would, after checking it was asked properly.
fn model(i: &Interview, step: Step) -> String {
    let request = i.request(step);
    match step {
        Step::Question => {
            assert!(request.contains(&format!("question {} of {}", i.turns.len() + 1, i.setup.questions)));
            let label = if i.turns.len() == 1 { "FOLLOW-UP" } else { "QUESTION" };
            format!("{label}\nQuestion number {}?", i.turns.len() + 1)
        }
        Step::Feedback(n) => {
            assert!(request.contains(&format!("my answer to {}", n + 1)));
            for c in i.setup.kind.criteria() {
                assert!(request.contains(c), "{c}");
            }
            "Score: 3/5\n\n**What worked** It was clear.".into()
        }
        Step::Suggest(_) => {
            match i.setup.kind {
                Kind::Behavioral => assert!(["**Situation**", "**Task**", "**Action**", "**Result**"].iter().all(|p| request.contains(p))),
                Kind::Coding => assert!(request.contains("time and space in big-O")),
                Kind::SystemDesign => assert!(request.contains("trade-offs")),
                _ => {}
            }
            "A strong answer.\n\n**Why this works**\n- It's specific.".into()
        }
        Step::Report => {
            let scores: Vec<String> = i.setup.kind.criteria().iter().map(|c| format!("{c}: 4/5")).collect();
            format!("{}\n\n**Overall** You'd likely pass.", scores.join("\n"))
        }
    }
}

fn run(kind: Kind, style: Style) -> Interview {
    let setup = Setup { kind, style, questions: 3, role: "Engineer".into(), resume: "Built a billing system.".into(), ..Default::default() };
    let mut i = Interview::new(format!("{}-{style:?}", kind.id()), "2026-12-25 10:00".into(), 1_798_000_000, setup);
    let system = i.system_prompt(&find_personality("concise", &[]), "", &[], "");
    assert!(system.contains(kind.label()) && system.contains(kind.interviewer()) && system.contains("Built a billing system."));
    let mut step = i.next().unwrap();
    for _ in 0..40 {
        // Saved and loaded at every point, as after a crash.
        i = Interview::from_json(&i.to_json()).unwrap();
        let reply = model(&i, step);
        i.apply(step, &reply).unwrap();
        if i.finished() {
            return i;
        }
        step = match i.open_turn() {
            Some(n) => i.answer(&format!("my answer to {}", n + 1), 60).unwrap(),
            None => i.next().unwrap(),
        };
    }
    panic!("the interview never ended");
}

#[test]
fn every_template_runs_from_first_question_to_report() {
    let mut all = Vec::new();
    for kind in Kind::ALL {
        for style in [Style::Coach, Style::Mock] {
            let mut i = run(kind, style);
            assert_eq!(i.turns.len(), 3);
            assert!(i.turns[1].follow_up && !i.turns[2].follow_up);
            assert_eq!(i.turns.iter().filter(|t| t.score == Some(3)).count(), if style == Style::Coach { 3 } else { 0 });
            assert_eq!(i.report.as_ref().unwrap().overall(), Some(4.0));
            let step = i.suggest(1).unwrap();
            let reply = model(&i, step);
            i.apply(step, &reply).unwrap();
            let md = i.to_markdown();
            for part in ["## Report", "Question 2 (follow-up)", "my answer to 3", "**Suggested answer**", "**Why this works**"] {
                assert!(md.contains(part), "{part}");
            }
            all.push(i);
        }
    }
    let p = progress(&all);
    assert_eq!(p.len(), 6);
    assert!(p.iter().all(|p| p.finished == 2 && p.latest == 4.0));
}

#[test]
fn an_interrupted_interview_knows_where_it_was() {
    let setup = Setup { questions: 2, ..Default::default() };
    let mut i = Interview::new("x".into(), String::new(), 0, setup);
    assert_eq!(i.pending(), Some(Step::Question));
    i.apply(Step::Question, "First?").unwrap();
    assert_eq!(i.pending(), None);
    let step = i.answer("something", 5).unwrap();
    // The feedback never arrived.
    assert_eq!(i.pending(), Some(step));
    i.apply(step, "Score: 2/5\nThin.").unwrap();
    assert_eq!(i.pending(), None);
    assert_eq!(i.next(), Ok(Step::Question));

    i.setup.style = Style::Mock;
    assert_eq!(i.pending(), Some(Step::Question));
}
