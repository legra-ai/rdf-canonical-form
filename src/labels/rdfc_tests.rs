//! The W3C tests of RDF Dataset Canonicalization.

use {
    super::{
        line::{Line, NodeNumbers},
        rdfc::Rdfc10,
        work::{Exhausted, Work},
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, LanguageTag, Literal, Subject, Term, Triple},
    std::{
        collections::BTreeSet,
        fmt::Write as _,
        path::{Path, PathBuf},
    },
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
            Line::of(&triple, numbers)
        } else {
            let graph = Subject::try_from(this.term()).unwrap();
            Line::in_graph(&triple, &graph, numbers)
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
    let order = Rdfc10::order(&lines, numbers.len(), &mut Work::new(work))?;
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

#[test]
fn w3c_evaluation_tests() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rdf-canon");
    let mut inputs: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().ends_with("-in.nq"))
        .collect();
    inputs.sort();
    let mut passed = 0;
    for input in inputs {
        let name = input.to_string_lossy().replace("-in.nq", "-rdfc10.nq");
        let text = std::fs::read_to_string(&input).unwrap();
        let found = canonical(&text, 64 * 1024 * 1024);
        // One test has no result: it must be given up.
        let Ok(expected) = std::fs::read_to_string(&name) else {
            assert!(found.is_err(), "{name}");
            continue;
        };
        assert_eq!(found.unwrap(), expected, "{name}");
        passed += 1;
    }
    assert_eq!(passed, 63);
}
