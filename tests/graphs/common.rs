//! Graphs in a short notation, and a readable form of their order.

use {
    iri_rfc3987::Iri,
    rdf_canonical_form::{
        Comment, CommentPlace, DocumentOrder, NodeId, OrderedGraph, OrderingError, OrderingLimits,
        OrderingStage, SubjectTree, Value,
    },
    rdf_structural_model::{
        BlankNodeId, LanguageTag, Literal, LiteralFacets, Subject, Term, Triple,
    },
    sort_governor::{SorterConfig, SorterHandle, StaticPressure},
    std::{collections::BTreeMap, fmt::Write as _, sync::Arc},
};

/// A small generator of pseudo-random numbers (`SplitMix64`).
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for last in (1..items.len()).rev() {
            items.swap(last, self.below(last + 1));
        }
    }

    pub fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((bits ^ (bits >> 31)) % limit as u64).unwrap()
    }
}

/// The statements of a graph, in some order.
#[derive(Clone)]
pub struct Graph(pub Vec<Triple>);

impl Graph {
    /// Subjects and objects are `_:label` or an IRI. An object can also be
    /// a literal: `"text`, `"text@tag` or `"text^^datatype`.
    pub fn parse(statements: &[(&str, &str, &str)]) -> Self {
        Self(
            statements
                .iter()
                .map(|(subject, predicate, object)| {
                    let subject = Subject::try_from(Self::term(subject)).unwrap();
                    Triple::new(subject, Self::iri(predicate), Self::term(object))
                })
                .collect(),
        )
    }

    pub fn chain(length: usize) -> Self {
        let label = |n: usize| match n {
            0 => "urn:top".to_owned(),
            n => format!("_:n{n}"),
        };
        let labels: Vec<_> = (0..=length).map(label).collect();
        let statements: Vec<_> = labels
            .windows(2)
            .map(|pair| (pair[0].as_str(), "urn:p", pair[1].as_str()))
            .collect();
        Self::parse(&statements)
    }

    /// A graph of trees, dense in repeated content.
    pub fn random(random: &mut Random, nodes: usize) -> Self {
        let mut names = vec!["urn:a".to_owned(), "urn:b".to_owned()];
        let mut statements = Vec::new();
        for n in 0..nodes {
            let label = format!("_:n{n}");
            if random.below(5) > 0 {
                let parent = names[random.below(names.len())].clone();
                let property = format!("urn:p{}", random.below(2));
                statements.push((parent, property, label.clone()));
            }
            for _ in 0..random.below(3) {
                let property = format!("urn:p{}", random.below(3));
                let value = match random.below(3) {
                    0 => format!("urn:v{}", random.below(2)),
                    1 => format!("\"v{}", random.below(2)),
                    _ => format!("\"v{}@en", random.below(2)),
                };
                statements.push((label.clone(), property, value));
            }
            names.push(label);
        }
        let statements: Vec<_> = statements
            .iter()
            .map(|(s, p, o)| (s.as_str(), p.as_str(), o.as_str()))
            .collect();
        Self::parse(&statements)
    }

    pub fn reversed(&self) -> Self {
        Self(self.0.iter().rev().cloned().collect())
    }

    /// The same graph with its statements in another order and with other
    /// blank node labels.
    pub fn shuffled(&self, random: &mut Random) -> Self {
        let mut triples = self.0.clone();
        for at in (1..triples.len()).rev() {
            triples.swap(at, random.below(at + 1));
        }
        let mut labels = BTreeMap::new();
        let rename = &mut |node: &BlankNodeId<String>| {
            let next = labels.len();
            let salt = random.below(1000);
            let label = labels
                .entry(node.label().to_owned())
                .or_insert_with(|| format!("r{salt}-{next}"));
            BlankNodeId::try_new(node.scope().clone(), label.clone()).unwrap()
        };
        for triple in &mut triples {
            *triple = Self::renamed(triple.clone(), rename);
        }
        Self(triples)
    }

    pub fn renamed(
        triple: Triple,
        rename: &mut dyn FnMut(&BlankNodeId<String>) -> BlankNodeId<String>,
    ) -> Triple {
        let (subject, predicate, object) = triple.into_parts();
        let subject = match subject {
            Subject::BlankNode(node) => Subject::BlankNode(rename(&node)),
            other => other,
        };
        let object = match object {
            Term::BlankNode(node) => Term::BlankNode(rename(&node)),
            Term::Triple(nested) => Term::triple(Self::renamed(*nested, rename)),
            other => other,
        };
        Triple::new(subject, predicate, object)
    }

    pub fn iri(text: &str) -> Iri<String> {
        Iri::parse_owned(text.to_owned()).unwrap()
    }

    pub fn term(text: &str) -> Term {
        if let Some(label) = text.strip_prefix("_:") {
            let scope = Self::iri("urn:scope");
            let node = BlankNodeId::try_new(scope, label.to_owned());
            return Term::BlankNode(node.unwrap());
        }
        let Some(literal) = text.strip_prefix('"') else {
            return Term::Iri(Self::iri(text));
        };
        Term::Literal(if let Some((text, kind)) = literal.split_once("^^") {
            Literal::typed(text, Self::iri(kind)).unwrap()
        } else if let Some((text, tag)) = literal.split_once('@') {
            let tag = LanguageTag::try_new(tag.to_owned()).unwrap();
            Literal::language_tagged(text, tag)
        } else {
            Literal::string(literal)
        })
    }
}

/// Orders graphs.
pub struct Stage {
    sorter: SorterHandle,
    order: DocumentOrder,
    limits: OrderingLimits,
}

impl Stage {
    pub const MEMORY: u64 = 64 * 1024 * 1024;

    pub fn new() -> Self {
        Self::with(OrderingLimits::default(), Self::MEMORY)
    }

    pub fn with(limits: OrderingLimits, memory: u64) -> Self {
        let sorter = SorterHandle::spawn(
            SorterConfig::default(),
            32,
            Arc::new(StaticPressure::new(memory, 0)),
            std::env::temp_dir(),
        );
        Self {
            sorter,
            order: DocumentOrder::RdfToolkit,
            limits,
        }
    }

    pub fn in_form_1(mut self) -> Self {
        self.order = DocumentOrder::Form1;
        self
    }

    pub async fn graph(&self, graph: &Graph) -> Result<OrderedGraph, OrderingError> {
        let mut stage = OrderingStage::open(self.sorter.clone(), self.order, self.limits).await?;
        for triple in &graph.0 {
            stage.insert(triple.clone()).await?;
        }
        stage.finish().await
    }

    /// As [`Self::graph`], with comments.
    pub async fn commented(
        &self,
        graph: &Graph,
        comments: &[(CommentPlace, Comment)],
    ) -> Result<OrderedGraph, OrderingError> {
        let mut stage = OrderingStage::open(self.sorter.clone(), self.order, self.limits).await?;
        for (place, comment) in comments {
            stage.comment(place.clone(), comment.clone()).await?;
        }
        for triple in &graph.0 {
            stage.insert(triple.clone()).await?;
        }
        stage.finish().await
    }

    /// One line per statement, nested nodes indented.
    pub async fn order(&self, graph: &Graph) -> Result<String, OrderingError> {
        Self::subjects(&mut self.graph(graph).await?).await
    }

    /// A stage for a dataset.
    pub async fn dataset(&self) -> OrderingStage {
        OrderingStage::open_dataset(self.sorter.clone(), self.limits)
            .await
            .unwrap()
    }

    /// As [`Self::order`], for the current graph.
    pub async fn subjects(graph: &mut OrderedGraph) -> Result<String, OrderingError> {
        let mut text = String::new();
        while let Some(tree) = graph.next_subject().await? {
            match tree.subject(tree.top()) {
                Subject::Iri(iri) => writeln!(text, "<{iri}>").unwrap(),
                _ => match tree.label(tree.top()) {
                    Some(label) => writeln!(text, "_:{label}").unwrap(),
                    None => text.push_str("[]\n"),
                },
            }
            Self::write(&mut text, &tree, tree.top(), 1);
        }
        Ok(text)
    }

    fn write(text: &mut String, tree: &SubjectTree, node: NodeId, level: usize) {
        for property in tree.properties(node) {
            let predicate = property.predicate().as_str();
            let predicate = match predicate.strip_suffix("syntax-ns#type") {
                Some(_) => "type".to_owned(),
                None => format!("<{predicate}>"),
            };
            for value in property.values() {
                let indent = "  ".repeat(level);
                write!(text, "{indent}{predicate} ").unwrap();
                match value {
                    Value::Iri(iri) if iri.as_str().ends_with("#Ontology") => {
                        text.push_str("<urn:Ontology>\n");
                    }
                    Value::Iri(iri) => writeln!(text, "<{iri}>").unwrap(),
                    Value::Literal(literal) => Self::literal(text, literal),
                    Value::Label(node) => writeln!(text, "_:{}", node.label()).unwrap(),
                    Value::Triple(triple) => writeln!(text, "{triple:?}").unwrap(),
                    Value::Node(nested) => {
                        text.push_str("[]\n");
                        Self::write(text, tree, *nested, level + 1);
                    }
                }
            }
        }
    }

    pub fn literal(text: &mut String, literal: &Literal<String>) {
        write!(text, "\"{}\"", literal.lexical()).unwrap();
        let datatype = literal.metadata().datatype().as_str();
        match literal.metadata().facets() {
            LiteralFacets::Language(tag) => {
                write!(text, "@{}", tag.as_str()).unwrap();
            }
            _ if datatype.ends_with("#string") => {}
            _ => write!(text, "^^<{datatype}>").unwrap(),
        }
        text.push('\n');
    }
}
