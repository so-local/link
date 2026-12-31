use link_memory_tool::cli::EvaluationScaleSettings;

pub(super) fn atoms(settings: &EvaluationScaleSettings) -> Vec<String> {
    (0..settings.vocabulary)
        .map(|i| {
            let mut n = usize::from(i);
            let mut words = Vec::new();
            for _ in 0..3 {
                words.extend(settings.paragraphs[n % settings.paragraphs.len()].split_whitespace());
                n /= settings.paragraphs.len();
            }
            let mut text = format!("## Record {i:04}\n\n");
            let mut line = 0;
            for word in words {
                if line > 0 && line + word.len() + 1 > 60 {
                    text.push('\n');
                    line = 0;
                }
                if line > 0 {
                    text.push(' ');
                    line += 1;
                }
                text.push_str(word);
                line += word.len();
            }
            text
        })
        .collect()
}

pub(super) fn document(n: u64, settings: &EvaluationScaleSettings, atoms: &[String]) -> String {
    let mut state = n.wrapping_add(settings.seed).max(1);
    let mut chosen = Vec::new();
    while chosen.len() < usize::from(settings.passages_per_file) {
        // A fixed noncryptographic generator makes corpus composition reproducible.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let next = state as usize % atoms.len();
        if !chosen.contains(&next) {
            chosen.push(next);
        }
    }
    let mut text = format!("# {}\n\n", settings.title);
    for at in chosen {
        text.push_str(&atoms[at]);
        text.push_str("\n\n");
    }
    text
}

pub(super) fn long_anchor(n: u64, settings: &EvaluationScaleSettings) -> String {
    settings.long_anchor.replace("{id}", &format!("{n:04}"))
}

pub(super) fn long_document(
    n: u64,
    settings: &EvaluationScaleSettings,
    atoms: &[String],
) -> String {
    let mut text = format!("# {}\n\n", settings.title);
    let mut lines = 2;
    let mut at = n as usize;
    while lines < settings.long_lines as usize {
        let atom = &atoms[at % atoms.len()];
        text.push_str(atom);
        text.push_str("\n\n");
        lines += atom.lines().count() + 1;
        at += 37;
    }
    text.push_str(&long_anchor(n, settings));
    text.push('\n');
    text
}

#[test]
fn composed_sources_have_distinct_content_and_only_recorded_passages() {
    use std::collections::HashSet;
    let settings = super::settings();
    let atoms = atoms(&settings);
    let bank: HashSet<_> = super::vocabulary_suite()
        .documents
        .iter()
        .flat_map(|d| {
            link_memory_tool::semantic::passages(d.text.as_bytes())
                .into_iter()
                .map(move |p| d.text[p.start..p.end].to_string())
        })
        .collect();
    let mut documents = HashSet::new();
    for n in 0..1024 {
        let text = document(n, &settings, &atoms);
        assert!(documents.insert(link_memory_tool::semantic::hash(text.as_bytes())));
        for p in link_memory_tool::semantic::passages(text.as_bytes()) {
            assert!(bank.contains(&text[p.start..p.end]));
        }
    }
}
