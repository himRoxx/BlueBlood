use crate::dom::{Document, NodeKind};
use crate::fingerprint::Fingerprint;
use crate::http::{resolve_url, Http, Kind};
use crate::select;
use rquickjs::class::Trace;
use rquickjs::function::Opt;
use rquickjs::loader::{Loader, Resolver};
use rquickjs::prelude::*;
use rquickjs::{
    Array, ArrayBuffer, CatchResultExt, Class, Context, Ctx, Error, Exception, Function, JsLifetime,
    Module, Object, Persistent, Runtime, TypedArray, Value,
};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::Url;

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

struct Timer {
    id: u32,
    due: Instant,
    interval: Option<Duration>,
    callback: Persistent<Function<'static>>,
}

/// Functions returned by `bootstrap.js` for the host to call.
#[derive(Clone)]
struct Hooks {
    fire: Persistent<Function<'static>>,
    script_done: Persistent<Function<'static>>,
}

const MAX_SCRIPTS: usize = 128;
const MAX_SCRIPT_BYTES: usize = 1_500_000;
const MAX_TIMERS: usize = 64;
const JS_MEMORY_LIMIT: usize = 96 * 1024 * 1024;
const MAX_RELOADS: usize = 2;
/// How long after a worker message the page's pending timeouts are still awaited.
const WORKER_HOLD: Duration = Duration::from_secs(2);

struct Page {
    doc: Document,
    http: Http,
    url: String,
    timers: Vec<Timer>,
    next_timer: u32,
    executed_scripts: HashSet<usize>,
    scripts_run: usize,
    last_activity: Instant,
    inflight: u32,
    /// Set by `location.reload()`.
    reload: bool,
    hold_until: Option<Instant>,
    /// Node id to wrapper object, so a node is always the same JavaScript object.
    wrappers: Option<Persistent<Array<'static>>>,
    hooks: Option<Hooks>,
}

impl Page {
    fn touch(&mut self) {
        self.last_activity = Instant::now();
    }
}

fn with_page<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        f(borrow.as_mut().expect("page runtime is not active"))
    })
}

fn node_class<'js>(ctx: &Ctx<'js>, id: usize) -> rquickjs::Result<Class<'js, JsNode>> {
    let wrappers = with_page(|p| p.wrappers.clone())
        .ok_or(Error::Unknown)?
        .restore(ctx)?;
    let cached: Value = wrappers.get(id)?;
    if !cached.is_undefined() {
        return Class::<JsNode>::from_value(&cached);
    }
    let class = Class::instance(ctx.clone(), JsNode { id: id as u32 })?;
    wrappers.set(id, class.clone())?;
    Ok(class)
}

fn wrap_node<'js>(ctx: &Ctx<'js>, id: Option<usize>) -> rquickjs::Result<Value<'js>> {
    match id {
        Some(id) => Ok(node_class(ctx, id)?.into_value()),
        None => Ok(Value::new_null(ctx.clone())),
    }
}

fn node_array<'js>(ctx: &Ctx<'js>, ids: &[usize]) -> rquickjs::Result<Array<'js>> {
    let arr = Array::new(ctx.clone())?;
    for (i, id) in ids.iter().enumerate() {
        arr.set(i, node_class(ctx, *id)?)?;
    }
    Ok(arr)
}

fn bad_selector(ctx: &Ctx<'_>, selector: &str) -> Error {
    Exception::throw_syntax(ctx, &format!("'{selector}' is not a supported selector"))
}

#[derive(Clone, Trace, JsLifetime)]
#[rquickjs::class(rename = "Node")]
pub struct JsNode {
    id: u32,
}

impl JsNode {
    fn nid(&self) -> usize {
        self.id as usize
    }

    fn url_attr(&self, name: &str) -> String {
        with_page(|p| match p.doc.attr(self.nid(), name) {
            Some(raw) => resolve_url(&p.url, raw).unwrap_or_else(|| raw.to_string()),
            None => String::new(),
        })
    }
}

#[rquickjs::methods]
impl JsNode {
    #[qjs(get, rename = "nodeType")]
    fn node_type(&self) -> u32 {
        with_page(|p| match p.doc.node(self.nid()).kind {
            NodeKind::Element { .. } => 1,
            NodeKind::Text { .. } => 3,
            NodeKind::Comment { .. } => 8,
            NodeKind::Document => 9,
            NodeKind::Doctype { .. } => 10,
            NodeKind::Fragment => 11,
        })
    }

    #[qjs(get, rename = "nodeName")]
    fn node_name(&self) -> String {
        with_page(|p| match &p.doc.node(self.nid()).kind {
            NodeKind::Element { name, .. } => name.to_ascii_uppercase(),
            NodeKind::Text { .. } => "#text".into(),
            NodeKind::Comment { .. } => "#comment".into(),
            NodeKind::Document => "#document".into(),
            NodeKind::Doctype { name } => name.clone(),
            NodeKind::Fragment => "#document-fragment".into(),
        })
    }

    #[qjs(get, rename = "tagName")]
    fn tag_name(&self) -> String {
        self.node_name()
    }

    #[qjs(get)]
    fn id(&self) -> String {
        with_page(|p| p.doc.attr(self.nid(), "id").unwrap_or("").to_string())
    }

    #[qjs(set, rename = "id")]
    fn set_id(&self, value: String) {
        with_page(|p| p.doc.set_attr(self.nid(), "id", &value));
    }

    #[qjs(get)]
    fn lang(&self) -> String {
        with_page(|p| p.doc.attr(self.nid(), "lang").unwrap_or("").to_string())
    }

    #[qjs(set, rename = "lang")]
    fn set_lang(&self, value: String) {
        with_page(|p| p.doc.set_attr(self.nid(), "lang", &value));
    }

    #[qjs(get, rename = "className")]
    fn class_name(&self) -> String {
        with_page(|p| p.doc.attr(self.nid(), "class").unwrap_or("").to_string())
    }

    #[qjs(set, rename = "className")]
    fn set_class_name(&self, value: Coerced<String>) {
        with_page(|p| p.doc.set_attr(self.nid(), "class", &value.0));
    }

    #[qjs(get, rename = "textContent")]
    fn text_content(&self) -> String {
        with_page(|p| p.doc.text_content(self.nid()))
    }

    #[qjs(set, rename = "textContent")]
    fn set_text_content(&self, value: Coerced<String>) {
        with_page(|p| {
            p.doc.set_text_content(self.nid(), &value.0);
            p.touch();
        });
    }

    #[qjs(get, rename = "innerHTML")]
    fn inner_html(&self) -> String {
        with_page(|p| p.doc.inner_html(self.nid()))
    }

    #[qjs(set, rename = "innerHTML")]
    fn set_inner_html(&self, value: Coerced<String>) {
        with_page(|p| {
            p.doc.set_inner_html(self.nid(), &value.0);
            p.touch();
        });
    }

    #[qjs(get, rename = "outerHTML")]
    fn outer_html(&self) -> String {
        with_page(|p| p.doc.outer_html(self.nid()))
    }

    #[qjs(get, rename = "innerText")]
    fn inner_text(&self) -> String {
        self.text_content()
    }

    #[qjs(set, rename = "innerText")]
    fn set_inner_text(&self, value: Coerced<String>) {
        self.set_text_content(value);
    }

    #[qjs(get)]
    fn href(&self) -> String {
        self.url_attr("href")
    }

    #[qjs(set, rename = "href")]
    fn set_href(&self, value: Coerced<String>) {
        with_page(|p| p.doc.set_attr(self.nid(), "href", &value.0));
    }

    #[qjs(get)]
    fn src(&self) -> String {
        self.url_attr("src")
    }

    #[qjs(set, rename = "src")]
    fn set_src(&self, value: Coerced<String>) {
        with_page(|p| p.doc.set_attr(self.nid(), "src", &value.0));
    }

    #[qjs(get)]
    fn value(&self) -> String {
        with_page(|p| {
            p.doc
                .attr(self.nid(), "value")
                .map(|s| s.to_string())
                .unwrap_or_else(|| p.doc.text_content(self.nid()))
        })
    }

    #[qjs(set, rename = "value")]
    fn set_value(&self, value: Coerced<String>) {
        with_page(|p| p.doc.set_attr(self.nid(), "value", &value.0));
    }

    #[qjs(get, rename = "parentNode")]
    fn parent_node<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let parent = with_page(|p| p.doc.node(self.nid()).parent);
        wrap_node(&ctx, parent)
    }

    #[qjs(get, rename = "parentElement")]
    fn parent_element<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let parent = with_page(|p| {
            p.doc
                .node(self.nid())
                .parent
                .filter(|id| p.doc.is_element(*id))
        });
        wrap_node(&ctx, parent)
    }

    #[qjs(get, rename = "firstChild")]
    fn first_child<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let child = with_page(|p| p.doc.node(self.nid()).children.first().copied());
        wrap_node(&ctx, child)
    }

    #[qjs(get, rename = "lastChild")]
    fn last_child<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let child = with_page(|p| p.doc.node(self.nid()).children.last().copied());
        wrap_node(&ctx, child)
    }

    #[qjs(get, rename = "nextSibling")]
    fn next_sibling<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let sib = with_page(|p| p.doc.next_sibling(self.nid()));
        wrap_node(&ctx, sib)
    }

    #[qjs(get, rename = "previousSibling")]
    fn previous_sibling<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let sib = with_page(|p| p.doc.previous_sibling(self.nid()));
        wrap_node(&ctx, sib)
    }

    #[qjs(get, rename = "childNodes")]
    fn child_nodes<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Array<'js>> {
        let ids = with_page(|p| p.doc.node(self.nid()).children.clone());
        node_array(&ctx, &ids)
    }

    #[qjs(get)]
    fn children<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Array<'js>> {
        let ids = with_page(|p| p.doc.element_children(self.nid()));
        node_array(&ctx, &ids)
    }

    #[qjs(get, rename = "documentElement")]
    fn document_element<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let id = with_page(|p| p.doc.document_element());
        wrap_node(&ctx, id)
    }

    #[qjs(get)]
    fn head<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let id = with_page(|p| p.doc.find_tag(p.doc.root, "head"));
        wrap_node(&ctx, id)
    }

    #[qjs(get)]
    fn body<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let id = with_page(|p| p.doc.find_tag(p.doc.root, "body"));
        wrap_node(&ctx, id)
    }

    #[qjs(get)]
    fn title(&self) -> String {
        with_page(|p| {
            if self.nid() != p.doc.root {
                return p.doc.attr(self.nid(), "title").unwrap_or("").to_string();
            }
            p.doc
                .find_tag(p.doc.root, "title")
                .map(|id| p.doc.text_content(id))
                .unwrap_or_default()
        })
    }

    #[qjs(set, rename = "title")]
    fn set_title(&self, value: Coerced<String>) {
        with_page(|p| {
            if self.nid() != p.doc.root {
                p.doc.set_attr(self.nid(), "title", &value.0);
            } else if let Some(id) = p.doc.find_tag(p.doc.root, "title") {
                p.doc.set_text_content(id, &value.0);
            }
        });
    }

    #[qjs(rename = "getAttribute")]
    fn get_attribute<'js>(&self, ctx: Ctx<'js>, name: String) -> rquickjs::Result<Value<'js>> {
        // A missing attribute is `null`, not `undefined`; libraries compare against it.
        match with_page(|p| p.doc.attr(self.nid(), &name).map(|s| s.to_string())) {
            Some(value) => Ok(rquickjs::String::from_str(ctx, &value)?.into_value()),
            None => Ok(Value::new_null(ctx)),
        }
    }

    #[qjs(rename = "getAttributeNames")]
    fn get_attribute_names(&self) -> Vec<String> {
        with_page(|p| match &p.doc.node(self.nid()).kind {
            NodeKind::Element { attrs, .. } => attrs.iter().map(|(k, _)| k.clone()).collect(),
            _ => Vec::new(),
        })
    }

    #[qjs(rename = "setAttribute")]
    fn set_attribute(&self, name: String, value: Coerced<String>) {
        with_page(|p| {
            p.doc.set_attr(self.nid(), &name.to_ascii_lowercase(), &value.0);
            p.touch();
        });
    }

    #[qjs(rename = "hasAttribute")]
    fn has_attribute(&self, name: String) -> bool {
        with_page(|p| p.doc.attr(self.nid(), &name).is_some())
    }

    #[qjs(rename = "removeAttribute")]
    fn remove_attribute(&self, name: String) {
        with_page(|p| p.doc.remove_attr(self.nid(), &name));
    }

    #[qjs(rename = "getElementById")]
    fn get_element_by_id<'js>(&self, ctx: Ctx<'js>, id: String) -> rquickjs::Result<Value<'js>> {
        let found = with_page(|p| p.doc.get_element_by_id(p.doc.root, &id));
        wrap_node(&ctx, found)
    }

    #[qjs(rename = "getElementsByTagName")]
    fn get_elements_by_tag_name<'js>(&self, ctx: Ctx<'js>, tag: String) -> rquickjs::Result<Array<'js>> {
        let ids = with_page(|p| {
            let mut all = Vec::new();
            p.doc.walk_elements(self.nid(), &mut all);
            all.into_iter()
                .filter(|id| {
                    *id != self.nid()
                        && (tag == "*"
                            || p.doc
                                .tag_name(*id)
                                .is_some_and(|t| t.eq_ignore_ascii_case(&tag)))
                })
                .collect::<Vec<_>>()
        });
        node_array(&ctx, &ids)
    }

    #[qjs(rename = "getElementsByClassName")]
    fn get_elements_by_class_name<'js>(
        &self,
        ctx: Ctx<'js>,
        class: String,
    ) -> rquickjs::Result<Array<'js>> {
        let ids = with_page(|p| {
            let wanted: Vec<&str> = class.split_whitespace().collect();
            let mut all = Vec::new();
            p.doc.walk_elements(self.nid(), &mut all);
            all.into_iter()
                .filter(|id| {
                    *id != self.nid()
                        && !wanted.is_empty()
                        && p.doc.attr(*id, "class").is_some_and(|c| {
                            wanted.iter().all(|w| c.split_whitespace().any(|part| part == *w))
                        })
                })
                .collect::<Vec<_>>()
        });
        node_array(&ctx, &ids)
    }

    #[qjs(rename = "querySelector")]
    fn query_selector<'js>(&self, ctx: Ctx<'js>, selector: String) -> rquickjs::Result<Value<'js>> {
        match with_page(|p| select::query_all(&p.doc, self.nid(), &selector)) {
            Some(found) => wrap_node(&ctx, found.first().copied()),
            None => Err(bad_selector(&ctx, &selector)),
        }
    }

    #[qjs(rename = "querySelectorAll")]
    fn query_selector_all<'js>(&self, ctx: Ctx<'js>, selector: String) -> rquickjs::Result<Array<'js>> {
        match with_page(|p| select::query_all(&p.doc, self.nid(), &selector)) {
            Some(found) => node_array(&ctx, &found),
            None => Err(bad_selector(&ctx, &selector)),
        }
    }

    fn matches<'js>(&self, ctx: Ctx<'js>, selector: String) -> rquickjs::Result<bool> {
        with_page(|p| select::matches(&p.doc, self.nid(), &selector))
            .ok_or_else(|| bad_selector(&ctx, &selector))
    }

    fn closest<'js>(&self, ctx: Ctx<'js>, selector: String) -> rquickjs::Result<Value<'js>> {
        let mut cur = Some(self.nid());
        while let Some(id) = cur {
            let (hit, parent) = with_page(|p| (select::matches(&p.doc, id, &selector), p.doc.node(id).parent));
            match hit {
                Some(true) => return wrap_node(&ctx, Some(id)),
                Some(false) => cur = parent,
                None => return Err(bad_selector(&ctx, &selector)),
            }
        }
        wrap_node(&ctx, None)
    }

    fn contains<'js>(&self, other: Opt<Value<'js>>) -> bool {
        let Some(other) = other.0.and_then(|v| Class::<JsNode>::from_value(&v).ok()) else {
            return false;
        };
        let start = other.borrow().nid();
        with_page(|p| {
            std::iter::successors(Some(start), |id| p.doc.node(*id).parent).any(|id| id == self.nid())
        })
    }

    #[qjs(rename = "createElement")]
    fn create_element<'js>(&self, ctx: Ctx<'js>, name: String) -> rquickjs::Result<Class<'js, JsNode>> {
        let id = with_page(|p| p.doc.create_element(&name));
        node_class(&ctx, id)
    }

    #[qjs(rename = "createTextNode")]
    fn create_text_node<'js>(&self, ctx: Ctx<'js>, data: Coerced<String>) -> rquickjs::Result<Class<'js, JsNode>> {
        let id = with_page(|p| p.doc.create_text(&data.0));
        node_class(&ctx, id)
    }

    #[qjs(rename = "appendChild")]
    fn append_child<'js>(&self, child: Class<'js, JsNode>) -> rquickjs::Result<Class<'js, JsNode>> {
        let cid = child.borrow().nid();
        with_page(|p| {
            p.doc.append_child(self.nid(), cid);
            p.touch();
        });
        Ok(child)
    }

    #[qjs(rename = "removeChild")]
    fn remove_child<'js>(&self, child: Class<'js, JsNode>) -> rquickjs::Result<Class<'js, JsNode>> {
        let cid = child.borrow().nid();
        with_page(|p| {
            p.doc.detach(cid);
            p.touch();
        });
        Ok(child)
    }

    #[qjs(rename = "insertBefore")]
    fn insert_before<'js>(
        &self,
        child: Class<'js, JsNode>,
        before: Opt<Value<'js>>,
    ) -> rquickjs::Result<Class<'js, JsNode>> {
        let cid = child.borrow().nid();
        // `before` is often `null`, meaning "append".
        let bid = before
            .0
            .and_then(|v| Class::<JsNode>::from_value(&v).ok())
            .map(|n| n.borrow().nid());
        with_page(|p| {
            p.doc.insert_before(self.nid(), cid, bid);
            p.touch();
        });
        Ok(child)
    }

    fn remove(&self) {
        with_page(|p| {
            p.doc.detach(self.nid());
            p.touch();
        });
    }

    #[qjs(rename = "insertAdjacentHTML")]
    fn insert_adjacent_html(&self, position: String, html: Coerced<String>) {
        with_page(|p| {
            p.doc.insert_adjacent_html(self.nid(), &position, &html.0);
            p.touch();
        });
    }

    #[qjs(get)]
    fn dataset<'js>(&self, ctx: Ctx<'js>) -> rquickjs::Result<Object<'js>> {
        let obj = Object::new(ctx.clone())?;
        let attrs = with_page(|p| match &p.doc.node(self.nid()).kind {
            NodeKind::Element { attrs, .. } => attrs.clone(),
            _ => Vec::new(),
        });
        for (k, v) in attrs {
            if let Some(name) = k.strip_prefix("data-") {
                obj.set(name, v)?;
            }
        }
        Ok(obj)
    }
}

struct HttpResolver;

impl Resolver for HttpResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<rquickjs::loader::ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        if name.starts_with("http://") || name.starts_with("https://") {
            return Ok(name.to_string());
        }
        let base = if base.is_empty() {
            with_page(|p| p.url.clone())
        } else {
            base.to_string()
        };
        resolve_url(&base, name).ok_or(Error::Unknown)
    }
}

struct HttpLoader;

impl Loader for HttpLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<rquickjs::loader::ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js>> {
        if skip_script_url(name) {
            return Err(Error::Unknown);
        }
        let body = fetch_script(name).map_err(|_| Error::Unknown)?;
        if body.len() > MAX_SCRIPT_BYTES {
            return Err(Error::Unknown);
        }
        Module::declare(ctx.clone(), name, body)
    }
}

pub struct Renderer {
    timeout: Duration,
    wait_until: String,
    quiet: bool,
}

impl Renderer {
    pub fn new(timeout: Duration, wait_until: String, quiet: bool) -> Self {
        Self {
            timeout,
            wait_until,
            quiet,
        }
    }

    pub fn fetch_html(&self, mut http: Http, url: &str) -> Result<String, String> {
        let deadline = Instant::now() + self.timeout;
        let mut url = url.to_string();
        let mut reloads = 0;
        loop {
            let (html, final_url, returned, reload) = self.load_page(http, &url, deadline)?;
            if !reload || reloads >= MAX_RELOADS {
                return Ok(html);
            }
            // The same client is reused, so cookies carry over to the new load.
            reloads += 1;
            http = returned;
            url = final_url;
        }
    }

    /// Loads one document and runs its scripts. Returns the HTML, the final URL,
    /// the HTTP client, and whether the page asked to be reloaded.
    fn load_page(
        &self,
        http: Http,
        url: &str,
        deadline: Instant,
    ) -> Result<(String, String, Http, bool), String> {
        let page = http
            .get(Kind::Navigate, url)
            .map_err(|e| format!("fetch failed: {e}"))?;
        if page.body.is_empty() {
            return Err("empty response".into());
        }
        let final_url = page.url.clone();
        let doc = Document::parse(&page.body);
        let fingerprint = http.fingerprint.clone();

        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        runtime.set_memory_limit(JS_MEMORY_LIMIT);
        runtime.set_max_stack_size(512 * 1024);
        runtime.set_loader(HttpResolver, HttpLoader);
        let timed_out = Arc::new(AtomicBool::new(false));
        {
            let flag = timed_out.clone();
            runtime.set_interrupt_handler(Some(Box::new(move || {
                if Instant::now() >= deadline {
                    flag.store(true, Ordering::Relaxed);
                    true
                } else {
                    false
                }
            })));
        }
        let context = Context::full(&runtime).map_err(|e| e.to_string())?;

        PAGE.with(|slot| {
            *slot.borrow_mut() = Some(Page {
                doc,
                http,
                url: final_url.clone(),
                timers: Vec::new(),
                next_timer: 1,
                executed_scripts: HashSet::new(),
                scripts_run: 0,
                last_activity: Instant::now(),
                inflight: 0,
                reload: false,
                hold_until: None,
                wrappers: None,
                hooks: None,
            });
        });

        let result = context.with(|ctx| self.run_page(ctx, &final_url, &fingerprint, deadline));
        // Taken while the runtime is alive: the page holds JavaScript values.
        let page = PAGE.with(|slot| slot.borrow_mut().take());
        if timed_out.load(Ordering::Relaxed) && result.is_err() {
            return Err("timeout".into());
        }
        let html = result?;
        let page = page.ok_or("page runtime is not active")?;
        let reload = page.reload;
        Ok((html, final_url, page.http, reload))
    }

    fn run_page<'js>(
        &self,
        ctx: Ctx<'js>,
        url: &str,
        fingerprint: &Fingerprint,
        deadline: Instant,
    ) -> Result<String, String> {
        install_globals(&ctx, url, fingerprint)
            .catch(&ctx)
            .map_err(|e| format!("js init: {e:?}"))?;
        self.run_scripts(&ctx)?;
        fire(&ctx, "interactive").map_err(|e| e.to_string())?;
        drain(&ctx);
        if self.wait_until != "domcontentloaded" {
            fire(&ctx, "complete").map_err(|e| e.to_string())?;
            drain(&ctx);
        }
        if self.wait_until == "networkidle0" || self.wait_until == "load" {
            self.event_loop(&ctx, deadline)?;
        }
        Ok(with_page(|p| p.doc.serialize_document()))
    }

    fn run_scripts<'js>(&self, ctx: &Ctx<'js>) -> Result<(), String> {
        loop {
            let next = with_page(|p| {
                if p.scripts_run >= MAX_SCRIPTS {
                    return None;
                }
                p.doc
                    .collect_scripts()
                    .into_iter()
                    .find(|id| !p.executed_scripts.contains(id))
            });
            let Some(id) = next else { break };
            with_page(|p| {
                p.executed_scripts.insert(id);
                p.scripts_run += 1;
            });
            if let Err(err) = self.run_one_script(ctx, id) {
                if !self.quiet {
                    eprintln!("render: script error: {err}");
                }
            }
            drain(ctx);
        }
        Ok(())
    }

    fn run_one_script<'js>(&self, ctx: &Ctx<'js>, id: usize) -> Result<(), String> {
        let (typ, src, inline) = with_page(|p| {
            (
                p.doc.attr(id, "type").unwrap_or("").to_ascii_lowercase(),
                p.doc.attr(id, "src").map(|s| s.to_string()),
                p.doc.text_content(id),
            )
        });
        if !typ.is_empty()
            && typ != "text/javascript"
            && typ != "application/javascript"
            && typ != "module"
            && typ != "text/ecmascript"
            && typ != "application/ecmascript"
        {
            return Ok(());
        }
        let src = src.map(|s| with_page(|p| resolve_url(&p.url, &s).unwrap_or(s)));
        if src.as_deref().is_some_and(skip_script_url) {
            return Ok(());
        }
        let external = src.is_some();
        let (name, source) = match src {
            Some(url) => {
                let body = fetch_script(&url)?;
                (url, body)
            }
            None => (with_page(|p| p.url.clone()), inline),
        };
        if source.len() > MAX_SCRIPT_BYTES {
            return Ok(());
        }

        set_current_script(ctx, Some(id)).ok();
        let result = if typ == "module" {
            Module::evaluate(ctx.clone(), name, source)
                .catch(ctx)
                .map(|_| ())
                .map_err(|e| format!("{e:?}"))
        } else {
            ctx.eval::<(), _>(source)
                .catch(ctx)
                .map_err(|e| format!("{e:?}"))
        };
        set_current_script(ctx, None).ok();
        script_done(ctx, id, external).map_err(|e| e.to_string())?;
        result
    }

    fn event_loop<'js>(&self, ctx: &Ctx<'js>, deadline: Instant) -> Result<(), String> {
        let idle_for = Duration::from_millis(500);
        let settle_cap = Instant::now() + Duration::from_secs(5);
        loop {
            if Instant::now() >= deadline {
                return Err("timeout".into());
            }
            let settled = Instant::now() >= settle_cap;
            drain(ctx);
            let ran_timer = run_due_timers(ctx, !settled)?;
            // Promises queued by a timer can schedule the next one, so settle
            // them before deciding whether anything is still pending.
            drain(ctx);
            if ran_timer && !settled {
                self.run_scripts(ctx)?;
                drain(ctx);
            }
            if with_page(|p| p.reload) {
                break;
            }
            let (inflight, last, next_due, held) = with_page(|p| {
                let next = p.timers.iter().map(|t| t.due).min();
                let now = Instant::now();
                // Stop holding shortly before the deadline, to return the page
                // instead of a timeout.
                let held = p.hold_until.is_some_and(|until| now < until)
                    && now + Duration::from_secs(1) < deadline
                    && p.timers.iter().any(|t| t.interval.is_none());
                (p.inflight, p.last_activity, next, held)
            });
            if !held && inflight == 0 && (last.elapsed() >= idle_for || settled) {
                break;
            }
            if settled && !held {
                std::thread::sleep(Duration::from_millis(25));
                continue;
            }
            if let Some(due) = next_due {
                let now = Instant::now();
                if due > now {
                    let sleep = (due - now).min(Duration::from_millis(50));
                    std::thread::sleep(sleep);
                }
            } else {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        Ok(())
    }
}

fn skip_script_url(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    const SKIP: &[&str] = &[
        "googletagmanager.com",
        "google-analytics.com",
        "googlesyndication.com",
        "google.com/recaptcha",
        "gstatic.com/recaptcha",
        "doubleclick.net",
        "facebook.net",
        "connect.facebook",
        "hotjar.com",
        "newrelic.com",
        "nr-data.net",
        "clarity.ms",
        "cloudflareinsights.com",
    ];
    SKIP.iter().any(|host| url.contains(host))
}

fn fetch_script(url: &str) -> Result<String, String> {
    with_page(|p| {
        p.inflight += 1;
        let result = p.http.get(Kind::Script { page: &p.url }, url);
        p.inflight -= 1;
        p.touch();
        result.map(|r| r.body)
    })
}

fn drain<'js>(ctx: &Ctx<'js>) {
    let _ = ctx.drain_jobs();
}

fn run_due_timers<'js>(ctx: &Ctx<'js>, reschedule: bool) -> Result<bool, String> {
    let now = Instant::now();
    let due: Vec<u32> = with_page(|p| {
        p.timers
            .iter()
            .filter(|t| t.due <= now)
            .map(|t| t.id)
            .collect()
    });
    if due.is_empty() {
        return Ok(false);
    }
    for id in due {
        let callback = with_page(|p| {
            p.timers
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.callback.clone())
        });
        if let Some(cb) = callback {
            if let Ok(func) = cb.restore(ctx) {
                let _ = func.call::<_, ()>(()).catch(ctx);
            }
            with_page(|p| {
                if let Some(timer) = p.timers.iter_mut().find(|t| t.id == id) {
                    match timer.interval {
                        Some(interval) if reschedule => timer.due = Instant::now() + interval,
                        _ => p.timers.retain(|t| t.id != id),
                    }
                }
            });
        }
    }
    Ok(true)
}

fn set_current_script<'js>(ctx: &Ctx<'js>, id: Option<usize>) -> rquickjs::Result<()> {
    let document: Object = ctx.globals().get("document")?;
    document.set("currentScript", wrap_node(ctx, id)?)
}

fn fire<'js>(ctx: &Ctx<'js>, phase: &str) -> rquickjs::Result<()> {
    let Some(hooks) = with_page(|p| p.hooks.clone()) else {
        return Ok(());
    };
    let _ = hooks.fire.restore(ctx)?.call::<_, ()>((phase,)).catch(ctx);
    Ok(())
}

fn script_done<'js>(ctx: &Ctx<'js>, id: usize, external: bool) -> rquickjs::Result<()> {
    let Some(hooks) = with_page(|p| p.hooks.clone()) else {
        return Ok(());
    };
    let node = node_class(ctx, id)?;
    let _ = hooks.script_done.restore(ctx)?.call::<_, ()>((node, external)).catch(ctx);
    Ok(())
}

/// What page JavaScript sees of the chosen browser identity.
fn fingerprint_object<'js>(ctx: &Ctx<'js>, fp: &Fingerprint) -> rquickjs::Result<Object<'js>> {
    let obj = Object::new(ctx.clone())?;
    obj.set("family", format!("{:?}", fp.family).to_ascii_lowercase())?;
    obj.set("os", fp.os_label())?;
    obj.set("chromium", fp.is_chromium())?;
    obj.set("version", fp.version)?;
    obj.set("userAgent", fp.user_agent.as_str())?;
    obj.set("language", fp.language.as_str())?;
    obj.set("languages", fp.languages())?;
    obj.set("timezone", fp.timezone.as_str())?;
    obj.set("width", fp.screen.0)?;
    obj.set("height", fp.screen.1)?;
    obj.set("pixelRatio", fp.pixel_ratio)?;
    obj.set("cores", fp.cores)?;
    if let Some(memory) = fp.device_memory {
        obj.set("deviceMemory", memory)?;
    }
    obj.set("gpuVendor", fp.gpu_vendor)?;
    obj.set("gpuRenderer", fp.gpu_renderer)?;
    Ok(obj)
}

/// Runs `bootstrap.js`, handing it the native functions as arguments so that
/// none of them are visible on `window`.
fn install_globals<'js>(ctx: &Ctx<'js>, page_url: &str, fingerprint: &Fingerprint) -> rquickjs::Result<()> {
    let wrappers = Persistent::save(ctx, Array::new(ctx.clone())?);
    let root = with_page(|p| {
        p.wrappers = Some(wrappers);
        p.doc.root
    });
    Class::<JsNode>::define(&ctx.globals())?;
    ctx.globals().set("document", node_class(ctx, root)?)?;

    let parsed = Url::parse(page_url).unwrap_or_else(|_| Url::parse("https://localhost/").unwrap());
    let location = Object::new(ctx.clone())?;
    location.set("href", parsed.as_str())?;
    location.set("protocol", format!("{}:", parsed.scheme()))?;
    location.set("host", parsed.host_str().unwrap_or(""))?;
    location.set("hostname", parsed.host_str().unwrap_or(""))?;
    location.set("port", parsed.port().map(|p| p.to_string()).unwrap_or_default())?;
    location.set("pathname", parsed.path())?;
    location.set("search", parsed.query().map(|q| format!("?{q}")).unwrap_or_default())?;
    location.set("hash", parsed.fragment().map(|h| format!("#{h}")).unwrap_or_default())?;
    location.set("origin", parsed.origin().ascii_serialization())?;
    location.set("assign", Func::from(|_url: String| {}))?;
    location.set("replace", Func::from(|_url: String| {}))?;
    location.set("reload", Func::from(|| with_page(|p| p.reload = true)))?;
    location.set("toString", Func::from({
        let href = parsed.as_str().to_string();
        move || href.clone()
    }))?;

    ctx.globals().set(
        "setTimeout",
        Func::from(|callback: Function<'_>, delay: Opt<f64>| {
            schedule_timer(callback, delay.0.unwrap_or(0.0), false)
        }),
    )?;
    ctx.globals().set(
        "setInterval",
        Func::from(|callback: Function<'_>, delay: Opt<f64>| {
            schedule_timer(callback, delay.0.unwrap_or(0.0), true)
        }),
    )?;
    ctx.globals().set(
        "clearTimeout",
        Func::from(|id: Opt<Value<'_>>| {
            if let Some(id) = id.0.and_then(|v| v.as_number()) {
                with_page(|p| p.timers.retain(|t| f64::from(t.id) != id));
            }
        }),
    )?;
    ctx.globals().set("clearInterval", ctx.globals().get::<_, Function>("clearTimeout")?)?;

    let console = Object::new(ctx.clone())?;
    console.set(
        "log",
        Func::from(|msg: Opt<Coerced<String>>| {
            if let Some(msg) = msg.0 {
                eprintln!("{}", msg.0);
            }
        }),
    )?;
    for alias in ["warn", "error", "info"] {
        console.set(alias, console.get::<_, Function>("log")?)?;
    }
    for silent in ["debug", "trace", "group", "groupEnd"] {
        console.set(silent, Func::from(|| {}))?;
    }
    ctx.globals().set("console", console)?;

    let natives = Object::new(ctx.clone())?;
    natives.set("location", location)?;
    natives.set("fp", fingerprint_object(ctx, fingerprint)?)?;
    natives.set(
        "resolve",
        Func::from(|url: String, base: String| {
            let base = if base.is_empty() {
                with_page(|p| p.url.clone())
            } else {
                base
            };
            resolve_url(&base, &url).unwrap_or(url)
        }),
    )?;
    natives.set("fetch", Func::from(native_fetch))?;
    natives.set(
        "hold",
        Func::from(|| with_page(|p| p.hold_until = Some(Instant::now() + WORKER_HOLD))),
    )?;
    natives.set("sha", Func::from(native_sha))?;
    natives.set("fragment", Func::from(native_fragment))?;
    natives.set("comment", Func::from(native_comment))?;
    natives.set("clone", Func::from(native_clone))?;

    let install: Function = ctx.eval(include_str!("bootstrap.js"))?;
    let hooks: Object = install.call((natives,))?;
    let hooks = Hooks {
        fire: Persistent::save(ctx, hooks.get::<_, Function>("fire")?),
        script_done: Persistent::save(ctx, hooks.get::<_, Function>("scriptDone")?),
    };
    with_page(|p| p.hooks = Some(hooks));
    Ok(())
}

fn native_sha<'js>(ctx: Ctx<'js>, bits: u32, data: TypedArray<'js, u8>) -> rquickjs::Result<ArrayBuffer<'js>> {
    // SAFETY: no JavaScript runs while the slice is in use, so the buffer cannot
    // be changed or detached under it.
    let bytes = unsafe { data.as_bytes() }.ok_or(Error::Unknown)?;
    let digest = match bits {
        384 => Sha384::digest(bytes).to_vec(),
        512 => Sha512::digest(bytes).to_vec(),
        _ => Sha256::digest(bytes).to_vec(),
    };
    ArrayBuffer::new(ctx, digest)
}

fn native_fragment<'js>(ctx: Ctx<'js>) -> rquickjs::Result<Class<'js, JsNode>> {
    let id = with_page(|p| p.doc.alloc(NodeKind::Fragment));
    node_class(&ctx, id)
}

fn native_comment<'js>(ctx: Ctx<'js>, data: Coerced<String>) -> rquickjs::Result<Class<'js, JsNode>> {
    let id = with_page(|p| p.doc.alloc(NodeKind::Comment { data: data.0 }));
    node_class(&ctx, id)
}

fn native_clone<'js>(ctx: Ctx<'js>, node: Class<'js, JsNode>, deep: bool) -> rquickjs::Result<Class<'js, JsNode>> {
    let source = node.borrow().nid();
    let id = with_page(|p| p.doc.clone_node(source, deep));
    node_class(&ctx, id)
}

fn native_fetch<'js>(
    ctx: Ctx<'js>,
    url: String,
    method: String,
    headers: Vec<Vec<String>>,
    body: Option<String>,
) -> rquickjs::Result<Object<'js>> {
    let abs = with_page(|p| resolve_url(&p.url, &url).unwrap_or(url.clone()));
    let header_pairs: Vec<(String, String)> = headers
        .into_iter()
        .filter_map(|pair| {
            if pair.len() >= 2 {
                Some((pair[0].clone(), pair[1].clone()))
            } else {
                None
            }
        })
        .collect();
    let result = with_page(|p| {
        p.inflight += 1;
        let kind = Kind::Fetch { page: &p.url };
        let out = p.http.request(kind, &method, &abs, &header_pairs, body.as_deref());
        p.inflight -= 1;
        p.touch();
        out
    });
    match result {
        Ok(raw) => {
            let obj = Object::new(ctx.clone())?;
            obj.set("ok", raw.ok)?;
            obj.set("status", raw.status)?;
            obj.set("statusText", raw.status_text)?;
            obj.set("url", raw.url)?;
            obj.set("body", raw.body)?;
            let hdrs = Object::new(ctx.clone())?;
            for (k, v) in raw.headers {
                hdrs.set(k, v)?;
            }
            obj.set("headers", hdrs)?;
            Ok(obj)
        }
        Err(err) => Err(ctx.throw(
            rquickjs::String::from_str(ctx.clone(), &err)?.into_value(),
        )),
    }
}

fn schedule_timer(callback: Function<'_>, delay_ms: f64, interval: bool) -> u32 {
    if delay_ms > 5_000.0 {
        return 0;
    }
    let delay = Duration::from_millis(delay_ms.max(0.0) as u64);
    with_page(|p| {
        if p.timers.len() >= MAX_TIMERS {
            return 0;
        }
        let ctx = callback.ctx().clone();
        let persistent = Persistent::save(&ctx, callback);
        let id = p.next_timer;
        p.next_timer += 1;
        p.timers.push(Timer {
            id,
            due: Instant::now() + delay,
            interval: if interval { Some(delay.max(Duration::from_millis(1))) } else { None },
            callback: persistent,
        });
        id
    })
}
