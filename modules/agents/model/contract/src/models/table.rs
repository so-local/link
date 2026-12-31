//! Rows as a person reads them: aligned columns and what they say.

use super::resolve::Entry;

/// `$9`, `$8.3`, `$18.25`, `$0.075`: dollars a million tokens, as short as it reads.
pub fn price(dollars: f64) -> String {
    let text = format!("{dollars:.3}");
    format!("${}", text.trim_end_matches('0').trim_end_matches('.'))
}

/// A model's score as a row shows it: `55` where listed, `24*` where it is
/// estimated or guessed, a placed score cut to a whole number so it never
/// shows past its floor, blank where it has none.
pub fn cell(entry: &Entry) -> String {
    match (entry.score, entry.placed) {
        (Some(value), _) => score(value),
        (None, Some(placed)) => format!("{}*", score(placed.value.floor())),
        (None, None) => String::new(),
    }
}

/// The line that says what an asterisk in a score means, for a table that
/// has one.
pub const PLACED_LINE: &str =
    "* A score marked this way is not listed: it is estimated or guessed.";

/// What a table says when the row Enter accepts has a guessed score.
pub const GUESS_LINE: &str = "This score is a guess from the prices of nearby models.";

/// The lines under a table that has placed scores: what an asterisk means,
/// and that the row Enter accepts is a guess when it is.
pub fn placed_note(rows: &[Entry], accepts: usize) -> Vec<&'static str> {
    let mut note = Vec::new();
    if rows.iter().any(|e| e.placed.is_some()) {
        note.push(PLACED_LINE);
    }
    if rows.get(accepts).is_some_and(|e| e.how() == "guessed") {
        note.push(GUESS_LINE);
    }
    note
}

/// `55`, `41.5`.
pub fn score(value: f64) -> String {
    let text = format!("{value:.1}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Cells set in columns two spaces apart, each as wide as its widest
/// cell, the last left as it is. The header and each row, ends trimmed.
pub fn align(header: &[&str], rows: &[Vec<String>]) -> (String, Vec<String>) {
    let columns = header.len();
    let wide: Vec<usize> = (0..columns)
        .map(|at| {
            rows.iter()
                .map(|row| row.get(at).map_or(0, |cell| cell.chars().count()))
                .chain([header[at].chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: Vec<&str>| {
        let mut out = String::new();
        for (at, cell) in cells.iter().enumerate() {
            out += cell;
            if at + 1 < columns {
                out += &" ".repeat(wide[at] - cell.chars().count() + 2);
            }
        }
        out.trim_end().to_string()
    };
    (
        line(header.to_vec()),
        rows.iter()
            .map(|row| line(row.iter().map(String::as_str).collect()))
            .collect(),
    )
}

/// The default table: `model maker price/M score`, and a label for the
/// cheapest row, the recommended one and the top-scoring one. All are
/// shown, so each of their facts is present.
pub fn short(
    rows: &[Entry],
    cheapest: usize,
    recommended: usize,
    top: Option<usize>,
) -> (String, Vec<String>) {
    let scored = rows.iter().any(|row| row.level_score().is_some());
    let cells = rows
        .iter()
        .enumerate()
        .map(|(at, row)| {
            let mut labels = Vec::new();
            if cheapest == at {
                labels.push("cheapest");
            }
            if recommended == at {
                labels.push("recommended");
            }
            if top == Some(at) {
                labels.push("top score");
            }
            let mut cells = vec![
                row.name.clone(),
                row.maker.clone().unwrap_or_default(),
                row.price.map(price).unwrap_or_default(),
            ];
            if scored {
                cells.push(cell(row));
            }
            cells.push(labels.join(", "));
            cells
        })
        .collect::<Vec<_>>();
    match scored {
        true => align(&["model", "maker", "price/M", "score", ""], &cells),
        false => align(&["model", "maker", "price/M", ""], &cells),
    }
}

/// The full view: every column a filter can use, a fact Link doesn't hold
/// left blank, and the same labels where a row has them.
pub fn full(
    rows: &[Entry],
    cheapest: Option<&str>,
    recommended: Option<&str>,
    top: Option<&str>,
) -> (String, Vec<String>) {
    let scored = rows.iter().any(|row| row.level_score().is_some());
    let placed = rows.iter().any(|row| row.placed.is_some());
    let countried = rows.iter().any(|row| row.country.is_some());
    let cells = rows
        .iter()
        .map(|row| {
            let mut labels = Vec::new();
            if cheapest == Some(row.id.as_str()) {
                labels.push("cheapest");
            }
            if recommended == Some(row.id.as_str()) {
                labels.push("recommended");
            }
            if top == Some(row.id.as_str()) {
                labels.push("top score");
            }
            let license = match (&row.license, row.class) {
                (Some(name), Some(super::License::Restricted)) => format!("{name} (restricted)"),
                (Some(name), _) => name.clone(),
                (None, _) => String::new(),
            };
            let mut cells = vec![row.name.clone(), row.maker.clone().unwrap_or_default()];
            if countried {
                cells.push(row.country.clone().unwrap_or_default());
            }
            cells.extend([
                row.weights
                    .map(|w| w.as_str().to_string())
                    .unwrap_or_default(),
                license,
                row.price.map(price).unwrap_or_default(),
            ]);
            if scored {
                cells.push(cell(row));
            }
            if placed {
                cells.push(row.how().to_string());
            }
            cells.push(labels.join(", "));
            cells
        })
        .collect::<Vec<_>>();
    let mut header = vec!["model", "maker"];
    if countried {
        header.push("maker country");
    }
    header.extend(["weights", "license", "price/M"]);
    if scored {
        header.push("score");
    }
    if placed {
        header.push("score from");
    }
    header.push("");
    align(&header, &cells)
}

/// `Scores: Artificial Analysis v5.1, Dec 2026.`, the full view's one
/// line of source.
pub fn scores_line(index: &super::Index) -> String {
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let dated = index
        .dated
        .split_once('-')
        .and_then(|(year, month)| {
            let month: usize = month.parse().ok()?;
            Some(format!("{} {year}", months.get(month.checked_sub(1)?)?))
        })
        .unwrap_or_else(|| index.dated.clone());
    let name = index
        .name
        .strip_suffix(" Intelligence Index")
        .unwrap_or(&index.name);
    // A score the listing states no version for is dated by the day it was listed.
    match index.version.strip_prefix("listed ") {
        Some(day) => format!("Scores: {name}, as OpenRouter listed them on {day}."),
        None => format!("Scores: {name} {}, {dated}.", index.version),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_read_short() {
        assert_eq!(price(9.0), "$9");
        assert_eq!(price(8.3), "$8.3");
        assert_eq!(price(18.25), "$18.25");
        assert_eq!(score(55.0), "55");
        assert_eq!(score(41.5), "41.5");
    }

    #[test]
    fn columns_line_up_and_the_last_is_left_alone() {
        let rows = vec![
            vec![
                "Gemini Helium".into(),
                "Google".into(),
                "$9".into(),
                "55".into(),
                "recommended".into(),
            ],
            vec![
                "Fable 5.2".into(),
                "Anthropic".into(),
                "$48".into(),
                "62".into(),
                "top score".into(),
            ],
        ];
        let (head, lines) = align(&["model", "maker", "price/M", "score", ""], &rows);
        assert_eq!(head, "model          maker      price/M  score");
        assert_eq!(
            lines[0],
            "Gemini Helium  Google     $9       55     recommended"
        );
        assert_eq!(
            lines[1],
            "Fable 5.2      Anthropic  $48      62     top score"
        );
    }

    #[test]
    fn the_scores_line_names_the_index_version_and_month() {
        let index = super::super::Index {
            name: "Artificial Analysis Intelligence Index".into(),
            version: "v5.1".into(),
            dated: "2026-12".into(),
        };
        assert_eq!(
            scores_line(&index),
            "Scores: Artificial Analysis v5.1, Dec 2026."
        );
        let listed = crate::Index {
            version: "listed 2026-12-21".into(),
            ..index
        };
        assert_eq!(
            scores_line(&listed),
            "Scores: Artificial Analysis, as OpenRouter listed them on 2026-12-21."
        );
    }
}
