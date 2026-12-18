//! Groups: several reviews sent as one change, in stacks and bundles.
//!
//! A **stack** is read and landed in order, each part building on the one
//! before. A **bundle** is parts that don't depend on each other, in any
//! order. A part of either is a review, or another stack or bundle, so a
//! shared first step with three independent features on top is a stack
//! whose second part is a bundle.
//!
//! The group has a log of its own, holding its brief, its conversation
//! and one [`crate::Body::Group`] event with the whole shape, so the shape
//! never arrives half-changed. Its revision is everything together. Each
//! part stays a whole review in its own log, with its own pin, narrative
//! and verdict; the group has no verdict, only those of its parts.
//!
//! Here: the shape as written, and what follows from it. Which reviews
//! each part builds on, and what is wrong with the shape. No git, and no
//! files: whether a part's commits really contain what it builds on is
//! for the caller, who has a repo to ask.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// One part of a group, as the agent writes it: a review's file name on
/// its own, or an object for a review with more to say about it, or for a
/// stack or bundle inside this one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Written")]
pub struct Part {
    /// The file name of the part's log, beside the group's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    /// For a stack or bundle: what to call it. A review's is its brief's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<Vec<Part>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<Vec<Part>>,
    /// Reviews elsewhere in the group this also builds on, by file name:
    /// the links that nesting can't draw.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// What has to happen before this lands, in words: "30 days after the
    /// parts above ship".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_for: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Name(String),
    #[serde(rename_all = "snake_case")]
    Full {
        #[serde(default)]
        review: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        summary: Option<String>,
        #[serde(default)]
        stack: Option<Vec<Part>>,
        #[serde(default)]
        bundle: Option<Vec<Part>>,
        #[serde(default)]
        needs: Vec<String>,
        #[serde(default)]
        wait_for: Option<String>,
    },
}

impl From<Written> for Part {
    fn from(w: Written) -> Self {
        match w {
            Written::Name(n) => Part { review: Some(n), ..Default::default() },
            Written::Full { review, title, summary, stack, bundle, needs, wait_for } => Part { review, title, summary, stack, bundle, needs, wait_for },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Review,
    Stack,
    Bundle,
}

/// A part as the reviewer sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Node {
    pub kind: Kind,
    /// For a review, its file name.
    pub review: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub wait_for: Option<String>,
    /// The links written as `needs`, less any that name nothing here.
    pub needs: Vec<String>,
    pub parts: Vec<Node>,
}

/// A group's shape, resolved.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub root: Node,
    /// The review this was split from, by file name.
    pub split_from: Option<String>,
    /// Every review in it, in reading order.
    pub reviews: Vec<String>,
    /// For each review, every other it builds on, directly or not.
    pub builds_on: BTreeMap<String, Vec<String>>,
    /// What is wrong with the shape, in words the agent can act on.
    pub problems: Vec<String>,
}

/// Whether `name` is a review's file name and nothing else: never a path.
fn is_name(name: &str) -> bool {
    name.ends_with(".jsonl") && !name.starts_with('.') && !name.contains(['/', '\\'])
}

struct Reader<'a> {
    own: &'a str,
    exists: &'a dyn Fn(&str) -> bool,
    reviews: Vec<String>,
    titles: BTreeSet<String>,
    direct: BTreeMap<String, BTreeSet<String>>,
    problems: Vec<String>,
}

impl Reader<'_> {
    /// One part, or None when it can't be shown at all, having said why.
    fn part(&mut self, p: &Part) -> Option<Node> {
        let node = |kind, parts| Node { kind, review: None, title: p.title.clone(), summary: p.summary.clone(), wait_for: p.wait_for.clone(), needs: p.needs.clone(), parts };
        match (&p.review, &p.stack, &p.bundle) {
            (Some(name), None, None) => {
                let why = if !is_name(name) {
                    Some(format!("`{name}` is not the file name of a review beside this one"))
                } else if name == self.own {
                    Some("the group lists itself as one of its parts".into())
                } else if self.reviews.contains(name) {
                    Some(format!("`{name}` is in the group twice; use `needs` for a second link to it"))
                } else if !(self.exists)(name) {
                    Some(format!("there is no review called `{name}` in the inbox"))
                } else {
                    None
                };
                if let Some(why) = why {
                    self.problems.push(why);
                    return None;
                }
                self.reviews.push(name.clone());
                Some(Node { review: Some(name.clone()), ..node(Kind::Review, vec![]) })
            }
            (None, Some(parts), None) | (None, None, Some(parts)) => {
                let kind = if p.stack.is_some() { Kind::Stack } else { Kind::Bundle };
                // A note about it is filed under its title.
                if let Some(t) = p.title.as_ref().filter(|t| !self.titles.insert((*t).clone())) {
                    self.problems.push(format!("two parts are called “{t}”; give each stack and bundle its own title"));
                }
                let parts: Vec<Node> = parts.iter().filter_map(|c| self.part(c)).collect();
                if parts.is_empty() {
                    self.problems.push(format!("{} has no parts", p.title.as_ref().map_or("a stack or bundle".into(), |t| format!("“{t}”"))));
                    return None;
                }
                Some(node(kind, parts))
            }
            _ => {
                self.problems.push("each part is one thing: a `review`, a `stack` or a `bundle`".into());
                None
            }
        }
    }

    /// Keep the links that name a review in the group, then record what
    /// each review builds on: every review in the parts before it in each
    /// stack around it, and its links. Returns the reviews inside `n`.
    fn link(&mut self, n: &mut Node, before: &BTreeSet<String>) -> Vec<String> {
        let mut before = before.clone();
        n.needs.retain(|name| {
            let known = self.reviews.contains(name);
            if !known {
                self.problems.push(format!("`needs` names `{name}`, which is not a review in this group"));
            }
            known
        });
        before.extend(n.needs.iter().cloned());
        if let Some(name) = &n.review {
            self.direct.entry(name.clone()).or_default().extend(before);
            return vec![name.clone()];
        }
        let mut inside = Vec::new();
        for c in &mut n.parts {
            let got = self.link(c, &before);
            if n.kind == Kind::Stack {
                before.extend(got.iter().cloned());
            }
            inside.extend(got);
        }
        inside
    }
}

/// Read the shape of the group in the log called `own`. `exists` says
/// whether a review of that name is in the inbox.
///
/// A part that can't be used is left out and said so in `problems`, so
/// the reviewer still gets the rest. None when nothing is left.
pub fn read(own: &str, stack: Option<&[Part]>, bundle: Option<&[Part]>, split_from: Option<&str>, exists: &dyn Fn(&str) -> bool) -> Option<Group> {
    let mut r = Reader { own, exists, reviews: vec![], titles: BTreeSet::new(), direct: BTreeMap::new(), problems: vec![] };
    let top = Part { stack: stack.map(<[Part]>::to_vec), bundle: bundle.map(<[Part]>::to_vec), ..Default::default() };
    let mut root = r.part(&top)?;
    r.link(&mut root, &BTreeSet::new());
    let mut builds_on = BTreeMap::new();
    for name in &r.reviews {
        let mut seen = BTreeSet::new();
        let mut next: Vec<&String> = r.direct[name].iter().collect();
        while let Some(n) = next.pop() {
            if seen.insert(n.clone()) {
                next.extend(&r.direct[n]);
            }
        }
        if seen.remove(name) {
            r.problems.push(format!("`{name}` builds on itself, through the parts it needs; no order would let it land"));
        }
        // In reading order, as the reviewer is told them.
        builds_on.insert(name.clone(), r.reviews.iter().filter(|x| seen.contains(*x)).cloned().collect());
    }
    let split_from = split_from.filter(|n| {
        let ok = is_name(n) && *n != own && !r.reviews.iter().any(|x| x == n) && exists(n);
        if !ok {
            r.problems.push(format!("`split_from` names `{n}`, which is not another review in the inbox"));
        }
        ok
    });
    Some(Group { root, split_from: split_from.map(String::from), reviews: r.reviews, builds_on, problems: r.problems })
}

impl Group {
    /// Take a review out: one that turned out not to be usable as a part.
    /// False when that leaves nothing.
    pub(crate) fn leave_out(&mut self, name: &str) -> bool {
        fn prune(n: &mut Node, name: &str) -> bool {
            n.parts.retain_mut(|c| prune(c, name));
            n.needs.retain(|x| x != name);
            match &n.review {
                Some(r) => r != name,
                None => !n.parts.is_empty(),
            }
        }
        self.reviews.retain(|r| r != name);
        self.builds_on.remove(name);
        self.builds_on.values_mut().for_each(|on| on.retain(|r| r != name));
        prune(&mut self.root, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(json: &str) -> Group {
        #[derive(Deserialize)]
        struct S {
            stack: Option<Vec<Part>>,
            bundle: Option<Vec<Part>>,
            split_from: Option<String>,
        }
        let s: S = serde_json::from_str(json).unwrap();
        read("g.jsonl", s.stack.as_deref(), s.bundle.as_deref(), s.split_from.as_deref(), &|n| !n.starts_with("gone")).unwrap()
    }

    fn on(g: &Group, name: &str) -> String {
        g.builds_on[name].iter().map(|n| n.trim_end_matches(".jsonl")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_stack_with_a_bundle_with_a_stack_in_it() {
        let g = shape(r#"{"stack":["one.jsonl",{"title":"Features","bundle":[{"title":"Keys","stack":["k1.jsonl","k2.jsonl"]},"dev.jsonl"]},{"review":"old.jsonl","wait_for":"30 days"}],"split_from":"all.jsonl"}"#);
        assert_eq!(g.problems, Vec::<String>::new());
        assert_eq!(g.reviews, ["one.jsonl", "k1.jsonl", "k2.jsonl", "dev.jsonl", "old.jsonl"]);
        assert_eq!(on(&g, "one.jsonl"), "");
        assert_eq!(on(&g, "k2.jsonl"), "one k1");
        assert_eq!(on(&g, "dev.jsonl"), "one", "not on the rest of the bundle");
        assert_eq!(on(&g, "old.jsonl"), "one k1 k2 dev", "on all of the bundle before it");
        assert_eq!(g.root.parts[1].kind, Kind::Bundle);
        assert_eq!(g.root.parts[2].wait_for.as_deref(), Some("30 days"));
        assert_eq!(g.split_from.as_deref(), Some("all.jsonl"));
    }

    #[test]
    fn a_link_across_branches_brings_what_that_builds_on_too() {
        let g = shape(r#"{"bundle":[{"stack":["a.jsonl",{"review":"b.jsonl","needs":["d.jsonl"]}]},{"stack":["c.jsonl","d.jsonl"]}]}"#);
        assert_eq!(on(&g, "b.jsonl"), "a c d");
        assert_eq!(on(&g, "d.jsonl"), "c");
        assert!(g.problems.is_empty());
    }

    #[test]
    fn a_loop_is_found_however_it_is_made() {
        let g = shape(r#"{"stack":[{"review":"a.jsonl","needs":["b.jsonl"]},"b.jsonl"]}"#);
        assert_eq!(g.problems.len(), 2);
        assert!(g.problems[0].contains("`a.jsonl` builds on itself"), "{:?}", g.problems);
        assert_eq!(on(&g, "a.jsonl"), "b", "never itself");
    }

    #[test]
    fn what_cannot_be_used_is_said_and_the_rest_still_shows() {
        let g = shape(r#"{"bundle":["a.jsonl","a.jsonl","gone.jsonl","../x.jsonl","g.jsonl",{"title":"T","stack":[]},{"title":"T","stack":["b.jsonl"],"needs":["nope.jsonl"]},{"review":"c.jsonl","stack":["d.jsonl"]}],"split_from":"gone.jsonl"}"#);
        assert_eq!(g.reviews, ["a.jsonl", "b.jsonl"]);
        for part in ["twice", "no review called `gone", "`../x.jsonl` is not the file name", "lists itself", "“T” has no parts", "two parts are called", "needs` names `nope", "each part is one thing", "split_from"] {
            assert!(g.problems.iter().any(|p| p.contains(part)), "{part}: {:?}", g.problems);
        }
        assert!(read("g.jsonl", Some(&[]), None, None, &|_| true).is_none());
        assert!(read("g.jsonl", None, None, None, &|_| true).is_none());
    }
}
