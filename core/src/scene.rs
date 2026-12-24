//! Puts what a window says into lines, so that what belongs together stands together: groups under their name, a row of a table or a bar on
//! one line, running text with its links in it, and what lies on top first.

use std::collections::HashMap;

/// A box as an app tells it: left, top, width, height.
type Area = (i32, i32, i32, i32);

#[derive(Clone, Copy, PartialEq, Debug, serde::Deserialize)]
pub enum What {
    Words,
    Heading,
    Control,
    /// A cell with nothing in it, which keeps the others under their column.
    Gap,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct Piece {
    pub area: Area,
    pub text: String,
    /// What it goes by, without its number and state.
    pub name: String,
    pub what: What,
    /// The row of a table it is in.
    pub row: Option<usize>,
    /// That row is a table's, and not just something in a list.
    pub cells: bool,
    /// The paragraph it is a part of, over as many lines as that takes.
    pub flow: Option<usize>,
    /// The groups it is in, outermost first: which one, and its name.
    pub groups: Vec<(usize, String)>,
    /// It is in something that lies on top of the rest.
    pub top: bool,
}

/// Letters on one line, and how far apart what stands on it may be, in pixels.
const LONG: usize = 420;
const APART: i32 = 220;

fn plain(t: &str) -> String {
    t.trim().trim_end_matches([':', '*', ' ']).to_lowercase()
}

/// Nothing but a mark between other things.
pub fn mark(t: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| c.is_ascii_punctuation() || c.is_whitespace() || "•◦·▪‣›»«‹–—…".contains(c))
}

/// Whether `b` stands to the right of `a` on the same line.
fn beside(a: Area, b: Area) -> bool {
    let (mid, high) = (|x: Area| x.1 * 2 + x.3, a.3.min(b.3));
    // The words around a control, in a box that holds it too.
    let within = a.3 < b.3 * 3 && b.0 > a.0 && b.0 + b.2 <= a.0 + a.2 + 1;
    b.2 > 0 && a.2 > 0 && (mid(a) - mid(b)).abs() < high.max(8) && (within || b.0 >= a.0 + a.2 - 4 && b.0 - a.0 - a.2 < APART)
}

/// Without what is said twice: the label of a field, the name of a group at its beginning, marks between links.
pub fn sift(all: Vec<Piece>) -> Vec<Piece> {
    let named = |p: &Piece, n: &str| p.what == What::Control && plain(&p.name) == n;
    // A picture and the title under it often lead to the same place.
    let again = |i: usize, p: &Piece| {
        let link = |q: &Piece| q.what == What::Control && q.text.contains(" link \"");
        let near = |a: Area, b: Area| a.0 < b.0 + b.2 + 24 && b.0 < a.0 + a.2 + 24 && a.1 < b.1 + b.3 + 24 && b.1 < a.1 + a.3 + 24;
        link(p) && all[i.saturating_sub(4)..i].iter().any(|q| link(q) && (p.row.is_some() && q.row == p.row || near(p.area, q.area)) && plain(&q.name) == plain(&p.name))
    };
    let drop: Vec<bool> = all
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if !matches!(p.what, What::Words | What::Heading) {
                return again(i, p);
            }
            let n = plain(&p.name);
            let near = &all[i.saturating_sub(2)..(i + 3).min(all.len())];
            near.iter().any(|q| named(q, &n)) || p.groups.last().is_some_and(|g| plain(&g.1) == n)
        })
        .collect();
    let mut all: Vec<Piece> = all.into_iter().zip(drop).filter(|p| !p.1).map(|p| p.0).collect();
    // A name that is only what is in it, put together, says nothing.
    let mut first: HashMap<usize, bool> = HashMap::new();
    for p in &all {
        for (at, name) in &p.groups {
            first.entry(*at).or_insert_with(|| p.what != What::Heading && !p.name.is_empty() && plain(name).starts_with(&plain(&p.name)));
        }
    }
    all.iter_mut().for_each(|p| p.groups.retain(|g| !first[&g.0]));
    all
}

/// Only what can be pressed or typed in; of a sheet's cells the one that is chosen.
pub fn controls(all: Vec<Piece>) -> Vec<Piece> {
    all.into_iter().filter(|p| p.what == What::Control && !(p.text.contains(" cell \"") && !p.text.contains("selected") && !p.text.contains("focused"))).collect()
}

/// The lines, a deeper group one space further in.
pub fn lines(all: Vec<Piece>) -> Vec<String> {
    let (mut top, under): (Vec<Piece>, Vec<Piece>) = sift(all).into_iter().partition(|p| p.top);
    let covers = !top.is_empty() && !under.is_empty();
    let on_top = top.len();
    top.extend(under);
    let mut out: Vec<String> = vec![];
    let mut last: Option<&Piece> = None;
    for (i, p) in top.iter().enumerate() {
        if covers && i == on_top {
            out.push("(behind that:)".into());
            last = None;
        }
        let same = last.is_some_and(|l| l.groups == p.groups);
        let joins = same && last.is_some_and(|l| if p.row.is_some() && p.row == l.row { true } else if p.cells || l.cells { false } else { p.flow.is_some() && p.flow == l.flow || p.what != What::Heading && l.what != What::Heading && beside(l.area, p.area) });
        let line = out.last_mut().filter(|l| joins && (l.len() + p.text.len() < LONG || p.flow.is_some() && l.len() + p.text.len() < 3 * LONG));
        if let Some(line) = line {
            let running = p.row.is_none() && p.flow.is_some() && last.is_some_and(|l| l.flow == p.flow);
            let tight = running && p.text.starts_with([',', '.', ';', ':', ')', '\'', '’']);
            // Words of one sentence that are only written apart.
            let near = last.is_some_and(|l| !p.cells && l.what == What::Words && p.what == What::Words && beside(l.area, p.area) && p.area.0 - l.area.0 - l.area.2 < 9);
            *line += if tight { "" } else if running || near { " " } else { " | " };
            *line += &p.text;
            last = Some(p);
            continue;
        }
        if !same {
            let was: &[(usize, String)] = last.map_or(&[], |l| &l.groups);
            let kept = was.iter().zip(&p.groups).take_while(|(a, b)| a == b).count();
            for (depth, g) in p.groups.iter().enumerate().skip(kept) {
                out.push(format!("{}[{}]", " ".repeat(depth), g.1));
            }
        }
        let sign = match p.what {
            What::Heading => "# ",
            What::Words | What::Gap => "- ",
            What::Control => "",
        };
        out.push(format!("{}{sign}{}", " ".repeat(p.groups.len()), p.text));
        last = Some(p);
    }
    for l in &mut out {
        l.truncate(l.trim_end_matches([' ', '|']).len());
    }
    out.retain(|l| !matches!(l.trim(), "" | "-"));
    short(out)
}

/// Rows with nothing in them but their number take one line together.
fn short(all: Vec<String>) -> Vec<String> {
    let number = |l: &str| l.trim_start().strip_prefix("- ").and_then(|n| n.parse::<u32>().ok());
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < all.len() {
        let run = all[i..].iter().enumerate().take_while(|(k, l)| number(l).is_some_and(|n| Some(n) == number(&all[i]).map(|f| f + *k as u32))).count();
        if run >= 4 {
            out.push(format!("{} to {} (empty)", all[i], number(&all[i + run - 1]).unwrap_or_default()));
        } else {
            out.extend_from_slice(&all[i..i + run.max(1)]);
        }
        i += run.max(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(what: What, text: &str, area: Area) -> Piece {
        let name = text.split('"').nth(1).unwrap_or(text).to_string();
        Piece { area, text: text.into(), name, what, row: None, cells: false, flow: None, groups: vec![], top: false }
    }

    #[test]
    fn what_belongs_together_stands_together() {
        let within = |p: Piece, g: &str| Piece { groups: vec![(g.len(), g.into())], ..p };
        let all = vec![
            piece(What::Heading, "Shop", (0, 0, 100, 30)),
            within(piece(What::Words, "Delivery", (0, 40, 60, 20)), "Delivery"),
            within(piece(What::Control, "d1 radio \"By post\"", (0, 60, 20, 20)), "Delivery"),
            within(piece(What::Words, "By post", (24, 60, 60, 20)), "Delivery"),
            within(piece(What::Control, "d2 radio \"Collect\" (checked)", (0, 80, 20, 20)), "Delivery"),
            piece(What::Words, "Oak plank", (0, 120, 80, 20)),
            piece(What::Words, "24.00", (90, 120, 40, 20)),
            piece(What::Control, "d3 button \"Add\"", (140, 118, 60, 24)),
            piece(What::Words, "far away", (900, 120, 60, 20)),
        ];
        assert_eq!(lines(all), ["# Shop", "[Delivery]", " d1 radio \"By post\"", " d2 radio \"Collect\" (checked)", "- Oak plank | 24.00 | d3 button \"Add\"", "- far away"]);
    }

    #[test]
    fn lists_beside_each_other_take_a_line_and_groups_named_by_their_contents_no_name() {
        let item = |r: usize, x: i32, y: i32| Piece { row: Some(r), groups: vec![(7, "Home | Books | Travel".into())], ..piece(What::Control, &format!("d{r} link \"{}\"", ["", "Home", "Books", "Travel"][r]), (x, y, 50, 20)) };
        assert_eq!(lines(vec![item(1, 0, 0), item(2, 60, 0), item(3, 0, 30)]), ["d1 link \"Home\" | d2 link \"Books\"", "d3 link \"Travel\""]);
        assert_eq!(lines(vec![piece(What::Words, "11", (0, 0, 14, 20)), piece(What::Words, "results.", (18, 0, 50, 20))]), ["- 11 results."]);
    }

    #[test]
    fn tables_keep_their_columns_and_running_text_its_links() {
        let row = |r: usize, t: &str| Piece { row: Some(r), cells: true, ..piece(if t.is_empty() { What::Gap } else { What::Words }, t, (0, r as i32 * 20, 40, 20)) };
        let flow = |t: &str, what| Piece { flow: Some(9), ..piece(what, t, (0, 0, 40, 20)) };
        let mut all = vec![row(1, "3"), row(1, "Food"), row(1, ""), row(1, "395"), row(1, ""), flow("Accra is the capital of", What::Words), flow("d4 link \"Ghana\"", What::Control), flow(", by the sea.", What::Words)];
        all.extend((4..=26).map(|n| row(n, &n.to_string())));
        assert_eq!(lines(all), ["- 3 | Food |  | 395", "- Accra is the capital of d4 link \"Ghana\", by the sea.", "- 4 to 26 (empty)"]);
    }

    #[test]
    fn what_lies_on_top_comes_first() {
        let mut box_ = piece(What::Control, "d8 button \"Keep\"", (50, 50, 60, 20));
        (box_.top, box_.groups) = (true, vec![(1, "dialog: Discard it?, on top".into())]);
        assert_eq!(lines(vec![piece(What::Control, "d7 link \"Home\"", (0, 0, 60, 20)), box_]), ["[dialog: Discard it?, on top]", " d8 button \"Keep\"", "(behind that:)", "d7 link \"Home\""]);
        assert!(mark(" | ") && mark("◦") && !mark("✓") && !mark("a"));
    }
}
