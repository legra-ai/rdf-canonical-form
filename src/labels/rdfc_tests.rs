//! The W3C tests of RDF Dataset Canonicalization.

use {
    super::{
        line::{Line, NodeNumbers},
        ranks::Ranks,
        rdfc::Rdfc10,
        work::{Exhausted, Work},
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, LanguageTag, Literal, Subject, Term, Triple},
    std::{collections::BTreeSet, fmt::Write as _},
};

/// Reads one line of N-Quads.
struct Quad<'a>(&'a str);

impl Quad<'_> {
    fn line(text: &str, numbers: &mut NodeNumbers) -> Line {
        let mut this = Quad(text);
        let subject = Subject::try_from(this.term()).unwrap();
        let Term::Iri(predicate) = this.term() else {
            panic!("{text}");
        };
        let triple = Triple::new(subject, predicate, this.term());
        if this.0.trim_start().starts_with('.') {
            Line::of(&triple, None, numbers)
        } else {
            let graph = Subject::try_from(this.term()).unwrap();
            Line::of(&triple, Some(&graph), numbers)
        }
    }

    fn until(&mut self, end: impl Fn(char) -> bool) -> String {
        let (found, rest) = self.0.split_at(self.0.find(end).unwrap());
        self.0 = rest;
        found.to_owned()
    }

    fn iri(&mut self) -> Iri<String> {
        Iri::parse_owned(self.quoted('>')).unwrap()
    }

    fn term(&mut self) -> Term {
        self.0 = self.0.trim_start();
        match self.0.as_bytes()[0] {
            b'<' => Term::Iri(self.iri()),
            b'_' => {
                let label = self.until(char::is_whitespace)[2..].to_owned();
                let scope = Iri::parse_owned("urn:test".to_owned()).unwrap();
                Term::BlankNode(BlankNodeId::try_new(scope, label).unwrap())
            }
            _ => Term::Literal(self.literal()),
        }
    }

    /// The text up to `end`, without its escapes.
    fn quoted(&mut self, end: char) -> String {
        let mut text = String::new();
        let mut characters = self.0[1..].char_indices();
        let end = loop {
            match characters.next().unwrap() {
                (at, character) if character == end => break at,
                (_, '\\') => match characters.next().unwrap().1 {
                    kind @ ('u' | 'U') => {
                        let digits = if kind == 'u' { 4 } else { 8 };
                        let code: String =
                            (0..digits).map(|_| characters.next().unwrap().1).collect();
                        let code = u32::from_str_radix(&code, 16).unwrap();
                        text.push(char::from_u32(code).unwrap());
                    }
                    't' => text.push('\t'),
                    'b' => text.push('\u{8}'),
                    'n' => text.push('\n'),
                    'r' => text.push('\r'),
                    'f' => text.push('\u{C}'),
                    other => text.push(other),
                },
                (_, other) => text.push(other),
            }
        };
        self.0 = &self.0[end + 2..];
        text
    }

    fn literal(&mut self) -> Literal<String> {
        let text = self.quoted('"');
        if self.0.starts_with('@') {
            let tag = self.until(char::is_whitespace)[1..].to_owned();
            Literal::language_tagged(text, LanguageTag::try_new(tag).unwrap())
        } else if let Some(rest) = self.0.strip_prefix("^^") {
            self.0 = rest;
            Literal::typed(text, self.iri()).unwrap()
        } else {
            Literal::string(text)
        }
    }
}

fn canonical(input: &str, work: usize) -> Result<String, Exhausted> {
    let mut numbers = NodeNumbers::default();
    let lines: BTreeSet<_> = input
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| Quad::line(line, &mut numbers))
        .collect();
    let lines: Vec<_> = lines.into_iter().collect();
    let ranks = Ranks::new(numbers.len(), numbers.len());
    let order = Rdfc10::order(&lines, numbers.len(), &ranks, &mut Work::new(work))?;
    let mut names = vec![0; order.len()];
    for (name, node) in order.into_iter().enumerate() {
        names[node] = name;
    }
    let mut lines: Vec<_> = lines
        .iter()
        .map(|line| {
            line.render(|node, text| {
                let _ = write!(text, "c14n{}", names[node]);
            })
        })
        .collect();
    lines.sort_unstable();
    Ok(lines.concat())
}

macro_rules! cases {
    ($($number:literal)*) => {
        [$((
            $number,
            include_str!(concat!("../../tests/rdf-canon/test", $number, "-in.nq")),
            include_str!(concat!("../../tests/rdf-canon/test", $number, "-rdfc10.nq")),
        )),*]
    };
}

const WORK: usize = 64 * 1024 * 1024;

#[test]
fn w3c_evaluation_tests() {
    let cases = cases! {
        "001" "002" "003" "004" "005" "006" "008" "009" "010" "011" "013" "014"
        "016" "017" "018" "019" "020" "021" "022" "023" "024" "025" "026" "027"
        "028" "029" "030" "033" "034" "035" "036" "038" "039" "040" "043" "044"
        "045" "046" "047" "048" "053" "054" "055" "056" "057" "058" "059" "060"
        "061" "062" "063" "064" "065" "066" "067" "068" "069" "070" "071" "072"
        "073" "076" "077"
    };
    for (number, input, expected) in cases {
        assert_eq!(canonical(input, WORK).unwrap(), expected, "test{number}");
    }
}

/// Ten blank nodes that all refer to each other.
#[test]
fn w3c_negative_test() {
    let input = include_str!("../../tests/rdf-canon/test074-in.nq");
    assert!(canonical(input, WORK).is_err());
}
