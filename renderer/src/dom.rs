use html5ever::driver::{parse_document, parse_fragment, ParseOpts};
use html5ever::tendril::TendrilSink;
use html5ever::{LocalName, Namespace, QualName};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

#[derive(Clone, Debug)]
pub enum NodeKind {
    Document,
    Doctype { name: String },
    Element { name: String, attrs: Vec<(String, String)> },
    Text { data: String },
    Comment { data: String },
    /// A `DocumentFragment`: inserting it moves its children instead.
    Fragment,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub kind: NodeKind,
}

#[derive(Clone, Debug)]
pub struct Document {
    pub nodes: Vec<Node>,
    pub root: usize,
}

impl Document {
    pub fn parse(html: &str) -> Self {
        let rc = parse_document(RcDom::default(), ParseOpts::default()).one(html);
        Self::from_rcdom(&rc, rc.document.clone())
    }

    /// `context` is the tag the markup is being inserted into (`tr` only parses inside tables).
    pub fn parse_fragment(html: &str, context: &str) -> Self {
        let name = QualName::new(None, Namespace::from("http://www.w3.org/1999/xhtml"), LocalName::from(context));
        let rc = parse_fragment(
            RcDom::default(),
            ParseOpts::default(),
            name,
            Vec::new(),
            true,
        )
        .one(html);
        Self::from_rcdom(&rc, rc.document.clone())
    }

    fn from_rcdom(rc: &RcDom, handle: Handle) -> Self {
        let mut doc = Document {
            nodes: Vec::new(),
            root: 0,
        };
        doc.root = doc.import_handle(&handle);
        let _ = rc;
        doc
    }

    fn import_handle(&mut self, handle: &Handle) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            parent: None,
            children: Vec::new(),
            kind: NodeKind::Comment { data: String::new() },
        });
        let kind = match &handle.data {
            NodeData::Document => NodeKind::Document,
            NodeData::Doctype { name, .. } => NodeKind::Doctype {
                name: name.to_string(),
            },
            NodeData::Text { contents } => NodeKind::Text {
                data: contents.borrow().to_string(),
            },
            NodeData::Comment { contents } => NodeKind::Comment {
                data: contents.to_string(),
            },
            NodeData::Element { name, attrs, .. } => NodeKind::Element {
                name: name.local.to_string(),
                attrs: attrs
                    .borrow()
                    .iter()
                    .map(|a| (a.name.local.to_string(), a.value.to_string()))
                    .collect(),
            },
            NodeData::ProcessingInstruction { target, contents } => NodeKind::Comment {
                data: format!("?{} {}", target, contents),
            },
        };
        self.nodes[id].kind = kind;
        let children: Vec<Handle> = handle.children.borrow().iter().cloned().collect();
        for child in children {
            let cid = self.import_handle(&child);
            self.nodes[cid].parent = Some(id);
            self.nodes[id].children.push(cid);
        }
        id
    }

    pub fn alloc(&mut self, kind: NodeKind) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            parent: None,
            children: Vec::new(),
            kind,
        });
        id
    }

    pub fn create_element(&mut self, name: &str) -> usize {
        self.alloc(NodeKind::Element {
            name: name.to_ascii_lowercase(),
            attrs: Vec::new(),
        })
    }

    pub fn create_text(&mut self, data: &str) -> usize {
        self.alloc(NodeKind::Text {
            data: data.to_string(),
        })
    }

    pub fn node(&self, id: usize) -> &Node {
        &self.nodes[id]
    }

    pub fn is_element(&self, id: usize) -> bool {
        matches!(self.nodes[id].kind, NodeKind::Element { .. })
    }

    pub fn tag_name(&self, id: usize) -> Option<&str> {
        match &self.nodes[id].kind {
            NodeKind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn attr(&self, id: usize, name: &str) -> Option<&str> {
        match &self.nodes[id].kind {
            NodeKind::Element { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }

    pub fn set_attr(&mut self, id: usize, name: &str, value: &str) {
        if let NodeKind::Element { attrs, .. } = &mut self.nodes[id].kind {
            if let Some((_, v)) = attrs.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
                *v = value.to_string();
            } else {
                attrs.push((name.to_string(), value.to_string()));
            }
        }
    }

    pub fn remove_attr(&mut self, id: usize, name: &str) {
        if let NodeKind::Element { attrs, .. } = &mut self.nodes[id].kind {
            attrs.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        }
    }

    pub fn detach(&mut self, id: usize) {
        if let Some(parent) = self.nodes[id].parent {
            self.nodes[parent].children.retain(|c| *c != id);
            self.nodes[id].parent = None;
        }
    }

    pub fn clone_node(&mut self, id: usize, deep: bool) -> usize {
        let new_id = self.alloc(self.nodes[id].kind.clone());
        if deep {
            for child in self.nodes[id].children.clone() {
                let copy = self.clone_node(child, true);
                self.nodes[copy].parent = Some(new_id);
                self.nodes[new_id].children.push(copy);
            }
        }
        new_id
    }

    pub fn append_child(&mut self, parent: usize, child: usize) {
        if parent == child || self.is_ancestor(child, parent) {
            return;
        }
        if matches!(self.nodes[child].kind, NodeKind::Fragment) {
            for moved in self.nodes[child].children.clone() {
                self.append_child(parent, moved);
            }
            return;
        }
        self.detach(child);
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
    }

    pub fn insert_before(&mut self, parent: usize, child: usize, before: Option<usize>) {
        if parent == child || before == Some(child) || self.is_ancestor(child, parent) {
            return;
        }
        if matches!(self.nodes[child].kind, NodeKind::Fragment) {
            for moved in self.nodes[child].children.clone() {
                self.insert_before(parent, moved, before);
            }
            return;
        }
        self.detach(child);
        self.nodes[child].parent = Some(parent);
        if let Some(before) = before {
            if let Some(idx) = self.nodes[parent].children.iter().position(|c| *c == before) {
                self.nodes[parent].children.insert(idx, child);
                return;
            }
        }
        self.nodes[parent].children.push(child);
    }

    fn is_ancestor(&self, ancestor: usize, mut node: usize) -> bool {
        while let Some(parent) = self.nodes[node].parent {
            if parent == ancestor {
                return true;
            }
            node = parent;
        }
        false
    }

    pub fn text_content(&self, id: usize) -> String {
        match &self.nodes[id].kind {
            NodeKind::Text { data } | NodeKind::Comment { data } => data.clone(),
            NodeKind::Doctype { name } => name.clone(),
            _ => {
                let mut out = String::new();
                self.collect_text(id, &mut out);
                out
            }
        }
    }

    fn collect_text(&self, id: usize, out: &mut String) {
        match &self.nodes[id].kind {
            NodeKind::Text { data } => out.push_str(data),
            _ => {
                for child in &self.nodes[id].children {
                    self.collect_text(*child, out);
                }
            }
        }
    }

    pub fn set_text_content(&mut self, id: usize, text: &str) {
        match &mut self.nodes[id].kind {
            NodeKind::Text { data } | NodeKind::Comment { data } => {
                *data = text.to_string();
            }
            _ => {
                let children = self.nodes[id].children.clone();
                for child in children {
                    self.detach(child);
                }
                if !text.is_empty() {
                    let t = self.create_text(text);
                    self.append_child(id, t);
                }
            }
        }
    }

    pub fn inner_html(&self, id: usize) -> String {
        let mut out = String::new();
        for child in &self.nodes[id].children {
            self.serialize_node(*child, &mut out);
        }
        out
    }

    pub fn outer_html(&self, id: usize) -> String {
        let mut out = String::new();
        self.serialize_node(id, &mut out);
        out
    }

    pub fn serialize_document(&self) -> String {
        let mut out = String::new();
        for child in &self.nodes[self.root].children {
            self.serialize_node(*child, &mut out);
        }
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out
    }

    fn serialize_node(&self, id: usize, out: &mut String) {
        match &self.nodes[id].kind {
            NodeKind::Document | NodeKind::Fragment => {
                for child in &self.nodes[id].children {
                    self.serialize_node(*child, out);
                }
            }
            NodeKind::Doctype { name } => {
                out.push_str("<!DOCTYPE ");
                out.push_str(name);
                out.push('>');
            }
            NodeKind::Text { data } => {
                let raw = self.nodes[id]
                    .parent
                    .and_then(|p| self.tag_name(p))
                    .map(|t| matches!(t, "script" | "style" | "textarea" | "title"))
                    .unwrap_or(false);
                if raw {
                    out.push_str(data);
                } else {
                    escape_text(data, out);
                }
            }
            NodeKind::Comment { data } => {
                out.push_str("<!--");
                out.push_str(data);
                out.push_str("-->");
            }
            NodeKind::Element { name, attrs } => {
                out.push('<');
                out.push_str(name);
                for (k, v) in attrs {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    escape_attr(v, out);
                    out.push('"');
                }
                out.push('>');
                if !is_void(name) {
                    for child in &self.nodes[id].children {
                        self.serialize_node(*child, out);
                    }
                    out.push_str("</");
                    out.push_str(name);
                    out.push('>');
                }
            }
        }
    }

    pub fn set_inner_html(&mut self, id: usize, html: &str) {
        let children = self.nodes[id].children.clone();
        for child in children {
            self.detach(child);
        }
        self.insert_html_nodes(id, None, html);
    }

    pub fn insert_adjacent_html(&mut self, id: usize, position: &str, html: &str) {
        match position.to_ascii_lowercase().as_str() {
            "beforebegin" => {
                if let Some(parent) = self.nodes[id].parent {
                    self.insert_html_nodes(parent, Some(id), html);
                }
            }
            "afterbegin" => {
                let before = self.nodes[id].children.first().copied();
                self.insert_html_nodes(id, before, html);
            }
            "beforeend" => self.insert_html_nodes(id, None, html),
            "afterend" => {
                if let Some(parent) = self.nodes[id].parent {
                    let before = self.next_sibling(id);
                    self.insert_html_nodes(parent, before, html);
                }
            }
            _ => {}
        }
    }

    fn insert_html_nodes(&mut self, parent: usize, before: Option<usize>, html: &str) {
        let context = match self.tag_name(parent) {
            None | Some("html" | "head") => "body",
            Some(tag) => tag,
        };
        let frag = Document::parse_fragment(html, context);
        let kids = fragment_roots(&frag);
        let mut anchor = before;
        for child in kids {
            let imported = self.import_foreign(&frag, child);
            self.insert_before(parent, imported, anchor);
            anchor = self.next_sibling(imported);
        }
    }

    fn import_foreign(&mut self, src: &Document, id: usize) -> usize {
        let new_id = self.alloc(src.nodes[id].kind.clone());
        for child in &src.nodes[id].children {
            let cid = self.import_foreign(src, *child);
            self.nodes[cid].parent = Some(new_id);
            self.nodes[new_id].children.push(cid);
        }
        new_id
    }

    pub fn document_element(&self) -> Option<usize> {
        self.nodes[self.root]
            .children
            .iter()
            .copied()
            .find(|id| self.is_element(*id))
    }

    pub fn find_tag(&self, start: usize, tag: &str) -> Option<usize> {
        if self.tag_name(start).map(|t| t.eq_ignore_ascii_case(tag)).unwrap_or(false) {
            return Some(start);
        }
        for child in &self.nodes[start].children {
            if let Some(found) = self.find_tag(*child, tag) {
                return Some(found);
            }
        }
        None
    }

    pub fn get_element_by_id(&self, start: usize, id: &str) -> Option<usize> {
        if self.attr(start, "id") == Some(id) {
            return Some(start);
        }
        for child in &self.nodes[start].children {
            if let Some(found) = self.get_element_by_id(*child, id) {
                return Some(found);
            }
        }
        None
    }

    pub fn walk_elements(&self, start: usize, out: &mut Vec<usize>) {
        if self.is_element(start) {
            out.push(start);
        }
        for child in &self.nodes[start].children {
            self.walk_elements(*child, out);
        }
    }

    pub fn collect_scripts(&self) -> Vec<usize> {
        let mut all = Vec::new();
        self.walk_elements(self.root, &mut all);
        all.into_iter()
            .filter(|id| self.tag_name(*id) == Some("script"))
            .collect()
    }

    pub fn element_children(&self, id: usize) -> Vec<usize> {
        self.nodes[id]
            .children
            .iter()
            .copied()
            .filter(|c| self.is_element(*c))
            .collect()
    }

    pub fn previous_sibling(&self, id: usize) -> Option<usize> {
        let parent = self.nodes[id].parent?;
        let kids = &self.nodes[parent].children;
        let idx = kids.iter().position(|c| *c == id)?;
        if idx == 0 {
            None
        } else {
            Some(kids[idx - 1])
        }
    }

    pub fn next_sibling(&self, id: usize) -> Option<usize> {
        let parent = self.nodes[id].parent?;
        let kids = &self.nodes[parent].children;
        let idx = kids.iter().position(|c| *c == id)?;
        kids.get(idx + 1).copied()
    }
}

fn fragment_roots(frag: &Document) -> Vec<usize> {
    let mut kids: Vec<usize> = frag.nodes[frag.root]
        .children
        .iter()
        .copied()
        .filter(|id| !matches!(frag.nodes[*id].kind, NodeKind::Doctype { .. }))
        .collect();
    if kids.len() == 1 && frag.tag_name(kids[0]) == Some("html") {
        let html = kids[0];
        let html_kids = frag.nodes[html].children.clone();
        if let Some(body) = html_kids
            .iter()
            .copied()
            .find(|id| frag.tag_name(*id) == Some("body"))
        {
            return frag.nodes[body].children.clone();
        }
        kids = html_kids
            .into_iter()
            .filter(|id| frag.tag_name(*id) != Some("head"))
            .collect();
    }
    kids
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta"
            | "param" | "source" | "track" | "wbr"
    )
}

fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            _ => out.push(c),
        }
    }
}
