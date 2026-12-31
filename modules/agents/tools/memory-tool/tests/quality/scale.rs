//! Explicit measurements grow their own corpus within a disk budget.

mod data;
pub(super) mod resources;
mod run;

use link_actions::value::Validate;
use link_memory_tool::cli::{EvaluationDocument, EvaluationScaleSettings, EvaluationSuite};

pub(super) fn settings() -> EvaluationScaleSettings {
    let settings: EvaluationScaleSettings = toml::from_str(include_str!("scale.toml")).unwrap();
    settings.validate("scale").unwrap();
    settings
}

pub(super) fn vocabulary_suite() -> EvaluationSuite {
    let settings = settings();
    let atoms = data::atoms(&settings);
    let mut question = super::suite().questions.remove(0);
    question.judgments.clear();
    let mut suite = EvaluationSuite {
        name: "scale-vector-vocabulary".into(),
        cutoff: 5,
        minimum_first: 0,
        minimum_evidence: 0,
        documents: atoms
            .iter()
            .enumerate()
            .map(|(i, atom)| EvaluationDocument {
                path: format!("memory/scale-bank/{i}.md"),
                modified: settings.modified.clone(),
                text: format!("# {}\n\n{atom}\n", settings.title),
            })
            .collect(),
        questions: vec![question],
    };
    for n in 0..settings.long_files {
        suite.documents.push(EvaluationDocument {
            path: format!("memory/scale-bank/long-{n}.md"),
            modified: settings.modified.clone(),
            text: format!(
                "# {}\n\n{}\n",
                settings.title,
                data::long_anchor(n.into(), &settings)
            ),
        });
        let mut question = suite.questions[0].clone();
        question.id = format!("scale-long-{n}");
        question.query = settings.long_query.replace("{id}", &format!("{n:04}"));
        suite.questions.push(question);
    }
    let links = super::parse(include_str!("links.toml"));
    suite.documents.extend(links.documents);
    suite.questions.extend(links.questions);
    suite
}
