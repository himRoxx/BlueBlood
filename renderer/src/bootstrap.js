(function (native) {
  const g = globalThis;
  const fp = native.fp;
  const doc = g.document;
  const nodeProto = Object.getPrototypeOf(doc);

  g.window = g;
  g.self = g;
  g.top = g;
  g.parent = g;
  g.frames = g;

  function getter(target, name, get, set) {
    Object.defineProperty(target, name, { get: get, set: set, configurable: true, enumerable: true });
  }
  function method(target, name, value) {
    Object.defineProperty(target, name, { value: value, configurable: true, writable: true });
  }

  // ---- Events -------------------------------------------------------------

  const listeners = new WeakMap();

  function addEventListener(type, fn) {
    if (!fn) return;
    const target = this || g;
    let byType = listeners.get(target);
    if (!byType) listeners.set(target, (byType = {}));
    const list = byType[type] || (byType[type] = []);
    if (list.indexOf(fn) < 0) list.push(fn);
  }
  function removeEventListener(type, fn) {
    const byType = listeners.get(this || g);
    if (!byType || !byType[type]) return;
    byType[type] = byType[type].filter(function (other) { return other !== fn; });
  }
  function dispatchEvent(event) {
    const target = this || g;
    const path = [target];
    if (event.bubbles && target !== g) {
      for (let node = target.parentNode; node; node = node.parentNode) path.push(node);
      if (path[path.length - 1] === doc) path.push(g);
    }
    if (!event.target) event.target = event.srcElement = target;
    for (let i = 0; i < path.length && !event._stopped; i++) {
      const node = path[i];
      event.currentTarget = node;
      const byType = listeners.get(node);
      const calls = byType && byType[event.type] ? byType[event.type].slice() : [];
      const inline = node["on" + event.type];
      if (typeof inline === "function") calls.push(inline);
      for (let j = 0; j < calls.length; j++) {
        const outer = g.event;
        g.event = event;
        try {
          if (typeof calls[j] === "function") calls[j].call(node, event);
          else if (calls[j].handleEvent) calls[j].handleEvent(event);
        } catch (e) {
          console.error(e);
        }
        g.event = outer;
      }
    }
    return !event.defaultPrevented;
  }

  g.Event = function (type, init) {
    this.type = String(type);
    this.bubbles = !!(init && init.bubbles);
    this.cancelable = !!(init && init.cancelable);
    this.defaultPrevented = false;
    this.target = null;
    this.currentTarget = null;
    this.timeStamp = Date.now();
    this.isTrusted = false;
  };
  g.Event.prototype.preventDefault = function () { this.defaultPrevented = true; };
  g.Event.prototype.stopPropagation = function () { this._stopped = true; };
  g.Event.prototype.stopImmediatePropagation = g.Event.prototype.stopPropagation;
  g.Event.prototype.initEvent = function (type, bubbles, cancelable) {
    this.type = String(type);
    this.bubbles = !!bubbles;
    this.cancelable = !!cancelable;
  };
  g.CustomEvent = function (type, init) {
    g.Event.call(this, type, init);
    this.detail = init && init.detail;
  };
  g.CustomEvent.prototype = Object.create(g.Event.prototype);
  g.CustomEvent.prototype.initCustomEvent = function (type, bubbles, cancelable, detail) {
    this.initEvent(type, bubbles, cancelable);
    this.detail = detail;
  };

  [g, nodeProto].forEach(function (target) {
    method(target, "addEventListener", addEventListener);
    method(target, "removeEventListener", removeEventListener);
    method(target, "dispatchEvent", dispatchEvent);
  });
  method(nodeProto, "click", function () {
    this.dispatchEvent(new g.Event("click", { bubbles: true, cancelable: true }));
  });
  method(nodeProto, "focus", function () {});
  method(nodeProto, "blur", function () {});

  // ---- Node members not provided natively ----------------------------------

  g.Node = function Node() {};
  g.Node.prototype = nodeProto;
  g.Element = g.HTMLElement = g.Document = g.HTMLDocument = g.DocumentFragment = g.Node;
  ["ELEMENT_NODE:1", "TEXT_NODE:3", "COMMENT_NODE:8", "DOCUMENT_NODE:9", "DOCUMENT_FRAGMENT_NODE:11"].forEach(function (entry) {
    const parts = entry.split(":");
    g.Node[parts[0]] = nodeProto[parts[0]] = Number(parts[1]);
  });

  getter(nodeProto, "ownerDocument", function () { return this === doc ? null : doc; });
  getter(nodeProto, "isConnected", function () { return this === doc || doc.contains(this); });
  getter(nodeProto, "namespaceURI", function () { return "http://www.w3.org/1999/xhtml"; });
  getter(nodeProto, "localName", function () { return this.nodeName.toLowerCase(); });
  function characterData() { return this.nodeType === 3 || this.nodeType === 8 ? this.textContent : null; }
  function setCharacterData(v) { if (this.nodeType === 3 || this.nodeType === 8) this.textContent = v; }
  getter(nodeProto, "nodeValue", characterData, setCharacterData);
  getter(nodeProto, "data", characterData, setCharacterData);
  getter(nodeProto, "text", function () { return this.textContent; }, function (v) { this.textContent = v; });

  method(nodeProto, "cloneNode", function (deep) { return native.clone(this, !!deep); });
  method(nodeProto, "createDocumentFragment", function () { return native.fragment(); });
  method(nodeProto, "createComment", function (data) { return native.comment(data); });
  method(nodeProto, "createElementNS", function (ns, name) { return doc.createElement(name); });
  method(nodeProto, "hasChildNodes", function () { return this.firstChild !== null; });
  method(nodeProto, "replaceChild", function (next, old) {
    this.insertBefore(next, old);
    this.removeChild(old);
    return old;
  });
  function toNode(value) { return value && value.nodeType ? value : doc.createTextNode(value); }
  method(nodeProto, "append", function () {
    for (let i = 0; i < arguments.length; i++) this.appendChild(toNode(arguments[i]));
  });
  method(nodeProto, "prepend", function () {
    const first = this.firstChild;
    for (let i = 0; i < arguments.length; i++) this.insertBefore(toNode(arguments[i]), first);
  });
  method(nodeProto, "compareDocumentPosition", function (other) {
    if (other === this) return 0;
    function chain(node) {
      const out = [];
      for (; node; node = node.parentNode) out.unshift(node);
      return out;
    }
    const a = chain(this);
    const b = chain(other);
    if (a[0] !== b[0]) return 1 | 32 | 4;
    let i = 0;
    while (i < a.length && i < b.length && a[i] === b[i]) i++;
    if (i === a.length) return 16 | 4;
    if (i === b.length) return 8 | 2;
    const kids = a[i - 1].childNodes;
    return kids.indexOf(a[i]) < kids.indexOf(b[i]) ? 4 : 2;
  });

  getter(nodeProto, "firstElementChild", function () { return this.children[0] || null; });
  getter(nodeProto, "lastElementChild", function () { const c = this.children; return c[c.length - 1] || null; });
  getter(nodeProto, "childElementCount", function () { return this.children.length; });
  getter(nodeProto, "nextElementSibling", function () {
    let node = this.nextSibling;
    while (node && node.nodeType !== 1) node = node.nextSibling;
    return node;
  });
  getter(nodeProto, "previousElementSibling", function () {
    let node = this.previousSibling;
    while (node && node.nodeType !== 1) node = node.previousSibling;
    return node;
  });

  // Boolean form state: the attribute is the default, assignment overrides it.
  function flag(name, attribute) {
    const state = new WeakMap();
    getter(nodeProto, name, function () {
      return state.has(this) ? state.get(this) : this.hasAttribute(attribute);
    }, function (v) { state.set(this, !!v); });
  }
  flag("checked", "checked");
  flag("selected", "selected");
  getter(nodeProto, "disabled", function () { return this.hasAttribute("disabled"); }, function (v) {
    if (v) this.setAttribute("disabled", "");
    else this.removeAttribute("disabled");
  });
  getter(nodeProto, "type", function () {
    const set = this.getAttribute("type");
    if (set !== null) return set;
    return this.nodeName === "INPUT" ? "text" : "";
  }, function (v) { this.setAttribute("type", v); });
  ["name", "rel", "alt"].forEach(function (name) {
    getter(nodeProto, name, function () { return this.getAttribute(name) || ""; }, function (v) { this.setAttribute(name, v); });
  });

  const classLists = new WeakMap();
  getter(nodeProto, "classList", function () {
    let list = classLists.get(this);
    if (list) return list;
    const el = this;
    const read = function () { return el.className.split(/\s+/).filter(Boolean); };
    const write = function (parts) { el.setAttribute("class", parts.join(" ")); };
    list = {
      contains: function (name) { return read().indexOf(String(name)) >= 0; },
      add: function () {
        const parts = read();
        for (let i = 0; i < arguments.length; i++) if (parts.indexOf(arguments[i]) < 0) parts.push(arguments[i]);
        write(parts);
      },
      remove: function () {
        const gone = Array.prototype.slice.call(arguments);
        write(read().filter(function (part) { return gone.indexOf(part) < 0; }));
      },
      toggle: function (name, force) {
        const on = force === undefined ? !this.contains(name) : !!force;
        if (on) this.add(name);
        else this.remove(name);
        return on;
      },
      item: function (i) { return read()[i] || null; },
      get length() { return read().length; },
      toString: function () { return el.className; },
    };
    classLists.set(this, list);
    return list;
  });

  function makeStyle() {
    const style = {
      cssText: "", display: "", visibility: "", opacity: "", position: "", width: "", height: "",
      top: "", left: "", margin: "", padding: "", color: "", background: "", overflow: "", zIndex: "",
      cssFloat: "", boxSizing: "", zoom: "",
    };
    method(style, "setProperty", function (k, v) { this[k] = String(v); });
    method(style, "getPropertyValue", function (k) { return this[k] || ""; });
    method(style, "removeProperty", function (k) { delete this[k]; });
    return style;
  }
  const styles = new WeakMap();
  getter(nodeProto, "style", function () {
    let style = styles.get(this);
    if (!style) styles.set(this, (style = makeStyle()));
    return style;
  }, function (v) { this.style.cssText = String(v); });

  function box() {
    return { x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0 };
  }
  method(nodeProto, "getBoundingClientRect", box);
  method(nodeProto, "getClientRects", function () { return [box()]; });
  ["offsetWidth", "offsetHeight", "offsetTop", "offsetLeft", "scrollTop", "scrollLeft"].forEach(function (name) {
    getter(nodeProto, name, function () { return 0; }, function () {});
  });
  getter(nodeProto, "clientWidth", function () { return this === doc.documentElement ? g.innerWidth : 0; });
  getter(nodeProto, "clientHeight", function () { return this === doc.documentElement ? g.innerHeight : 0; });

  // Canvas: only the WebGL identity strings are spoofed; nothing is drawn.
  method(nodeProto, "getContext", function (type) {
    if (this.nodeName !== "CANVAS" || !/webgl/.test(type)) return null;
    const firefox = fp.family === "firefox";
    return {
      canvas: this,
      getExtension: function (name) {
        return name === "WEBGL_debug_renderer_info" ? { UNMASKED_VENDOR_WEBGL: 37445, UNMASKED_RENDERER_WEBGL: 37446 } : null;
      },
      getSupportedExtensions: function () { return ["WEBGL_debug_renderer_info"]; },
      getParameter: function (id) {
        if (id === 37445) return fp.gpuVendor;
        if (id === 37446) return fp.gpuRenderer;
        if (id === 7936) return firefox ? "Mozilla" : "WebKit";
        if (id === 7937) return firefox ? "Mozilla" : "WebKit WebGL";
        return null;
      },
    };
  });

  // ---- Document -------------------------------------------------------------

  let readyState = "loading";
  getter(doc, "readyState", function () { return readyState; });
  getter(doc, "location", function () { return native.location; });
  getter(doc, "defaultView", function () { return g; });
  getter(doc, "URL", function () { return native.location.href; });
  getter(doc, "documentURI", function () { return native.location.href; });
  getter(doc, "baseURI", function () { return native.location.href; });
  getter(doc, "activeElement", function () { return doc.body; });
  getter(doc, "scripts", function () { return doc.getElementsByTagName("script"); });
  getter(doc, "forms", function () { return doc.getElementsByTagName("form"); });
  getter(doc, "images", function () { return doc.getElementsByTagName("img"); });
  getter(doc, "links", function () { return doc.querySelectorAll("a[href], area[href]"); });
  doc.referrer = "";
  doc.characterSet = doc.charset = "UTF-8";
  doc.compatMode = "CSS1Compat";
  doc.hidden = false;
  doc.visibilityState = "visible";
  doc.currentScript = null;

  const cookies = {};
  getter(doc, "cookie", function () {
    return Object.keys(cookies).map(function (k) { return k + "=" + cookies[k]; }).join("; ");
  }, function (v) {
    const pair = String(v).split(";")[0];
    const eq = pair.indexOf("=");
    if (eq > 0) cookies[pair.slice(0, eq).trim()] = pair.slice(eq + 1).trim();
  });

  doc.getElementsByName = function (name) {
    return doc.getElementsByTagName("*").filter(function (el) { return el.getAttribute("name") === String(name); });
  };
  doc.createEvent = function () { return new g.CustomEvent(""); };
  doc.implementation = {
    hasFeature: function () { return true; },
    createHTMLDocument: function () {
      const html = doc.createElement("html");
      const head = html.appendChild(doc.createElement("head"));
      const body = html.appendChild(doc.createElement("body"));
      return {
        nodeType: 9,
        documentElement: html,
        head: head,
        body: body,
        implementation: doc.implementation,
        createElement: function (name) { return doc.createElement(name); },
        createTextNode: function (text) { return doc.createTextNode(text); },
        createComment: function (text) { return doc.createComment(text); },
        createDocumentFragment: function () { return doc.createDocumentFragment(); },
        getElementsByTagName: function (name) { return html.getElementsByTagName(name); },
        querySelector: function (s) { return html.querySelector(s); },
        querySelectorAll: function (s) { return html.querySelectorAll(s); },
      };
    },
  };

  // Queries return arrays; these exist for feature checks and polyfills.
  g.NodeList = function NodeList() {};
  g.HTMLCollection = function HTMLCollection() {};
  g.NodeList.prototype.forEach = Array.prototype.forEach;

  g.DOMParser = function DOMParser() {};
  g.DOMParser.prototype.parseFromString = function (markup) {
    const parsed = doc.implementation.createHTMLDocument();
    parsed.body.innerHTML = markup;
    return parsed;
  };

  // document.write is buffered and inserted after the writing script finishes.
  let written = "";
  doc.write = function () {
    if (readyState === "loading") written += Array.prototype.join.call(arguments, "");
  };
  doc.writeln = function () {
    doc.write(Array.prototype.join.call(arguments, "") + "\n");
  };
  doc.open = doc.close = function () {};

  // ---- Browser identity -----------------------------------------------------

  function Navigator() {}
  const chromium = fp.chromium;
  const firefox = fp.family === "firefox";
  const identity = {
    userAgent: fp.userAgent,
    appVersion: firefox ? "5.0 (" + fp.os + ")" : fp.userAgent.slice("Mozilla/".length),
    appName: "Netscape",
    appCodeName: "Mozilla",
    product: "Gecko",
    productSub: firefox ? "20100101" : "20030107",
    vendor: chromium ? "Google Inc." : firefox ? "" : "Apple Computer, Inc.",
    vendorSub: "",
    platform: fp.os === "Windows" ? "Win32" : fp.os === "macOS" ? "MacIntel" : "Linux x86_64",
    language: fp.language,
    languages: Object.freeze(fp.languages.slice()),
    hardwareConcurrency: fp.cores,
    maxTouchPoints: 0,
    webdriver: false,
    cookieEnabled: true,
    onLine: true,
    doNotTrack: firefox ? "unspecified" : null,
    pdfViewerEnabled: true,
  };
  identity.plugins = ["PDF Viewer", "Chrome PDF Viewer", "Chromium PDF Viewer", "Microsoft Edge PDF Viewer", "WebKit built-in PDF"].map(function (name) {
    return { name: name, filename: "internal-pdf-viewer", description: "Portable Document Format" };
  });
  identity.mimeTypes = [{ type: "application/pdf", suffixes: "pdf" }, { type: "text/pdf", suffixes: "pdf" }];
  if (firefox) identity.oscpu = fp.os === "Windows" ? "Windows NT 10.0; Win64; x64" : fp.os === "macOS" ? "Intel Mac OS X 10.15" : "Linux x86_64";
  if (fp.deviceMemory) identity.deviceMemory = fp.deviceMemory;
  if (chromium) {
    const brands = [
      { brand: fp.userAgent.indexOf(" Edg/") >= 0 ? "Microsoft Edge" : "Google Chrome", version: fp.version },
      { brand: "Chromium", version: fp.version },
    ];
    identity.userAgentData = {
      brands: brands,
      mobile: false,
      platform: fp.os,
      getHighEntropyValues: function () {
        return Promise.resolve({
          brands: brands,
          mobile: false,
          platform: fp.os,
          platformVersion: fp.os === "Windows" ? "19.0.0" : fp.os === "macOS" ? "15.5.0" : "",
          architecture: fp.os === "macOS" ? "arm" : "x86",
          bitness: "64",
          model: "",
          uaFullVersion: fp.version + ".0.0.0",
        });
      },
    };
    g.chrome = { app: { isInstalled: false }, csi: function () { return {}; }, loadTimes: function () { return {}; } };
  }
  Object.keys(identity).forEach(function (key) {
    getter(Navigator.prototype, key, function () { return identity[key]; });
  });
  method(Navigator.prototype, "javaEnabled", function () { return false; });
  method(Navigator.prototype, "sendBeacon", function () { return true; });
  g.Navigator = Navigator;
  g.navigator = new Navigator();

  const taskbar = fp.os === "Windows" ? 48 : fp.os === "macOS" ? 25 : 27;
  const depth = fp.os === "macOS" ? 30 : 24;
  g.screen = {
    width: fp.width, height: fp.height,
    availWidth: fp.width, availHeight: fp.height - taskbar, availTop: 0, availLeft: 0,
    colorDepth: depth, pixelDepth: depth,
    orientation: { type: "landscape-primary", angle: 0 },
  };
  g.innerWidth = g.outerWidth = fp.width;
  g.outerHeight = fp.height - taskbar;
  g.innerHeight = g.outerHeight - 87;
  g.devicePixelRatio = fp.pixelRatio;
  g.screenX = g.screenY = g.screenLeft = g.screenTop = g.scrollX = g.scrollY = g.pageXOffset = g.pageYOffset = 0;

  // QuickJS has no Intl; dates already follow the zone through TZ.
  g.Intl = {
    DateTimeFormat: function (locale, options) {
      if (!(this instanceof g.Intl.DateTimeFormat)) return new g.Intl.DateTimeFormat(locale, options);
      this.format = function (date) { return new Date(date === undefined ? Date.now() : date).toLocaleString(); };
      this.formatToParts = function () { return []; };
      this.resolvedOptions = function () {
        return { locale: fp.language, timeZone: (options && options.timeZone) || fp.timezone, calendar: "gregory", numberingSystem: "latn" };
      };
    },
    NumberFormat: function (locale, options) {
      if (!(this instanceof g.Intl.NumberFormat)) return new g.Intl.NumberFormat(locale, options);
      this.format = function (n) { return String(n); };
      this.resolvedOptions = function () { return { locale: fp.language }; };
    },
  };

  // ---- Window APIs ----------------------------------------------------------

  g.location = native.location;
  g.history = {
    length: 1,
    state: null,
    pushState: function () {},
    replaceState: function () {},
    back: function () {},
    forward: function () {},
    go: function () {},
  };

  function Storage() {
    this._data = {};
  }
  Storage.prototype.getItem = function (k) {
    k = String(k);
    return Object.prototype.hasOwnProperty.call(this._data, k) ? this._data[k] : null;
  };
  Storage.prototype.setItem = function (k, v) {
    this._data[String(k)] = String(v);
  };
  Storage.prototype.removeItem = function (k) {
    delete this._data[String(k)];
  };
  Storage.prototype.clear = function () {
    this._data = {};
  };
  Storage.prototype.key = function (i) {
    return Object.keys(this._data)[i] || null;
  };
  getter(Storage.prototype, "length", function () { return Object.keys(this._data).length; });
  g.localStorage = new Storage();
  g.sessionStorage = new Storage();

  const started = Date.now();
  g.performance = {
    now: function () { return Date.now() - started; },
    timeOrigin: started,
    timing: {},
  };

  g.getComputedStyle = function (el) { return (el && el.style) || makeStyle(); };
  g.matchMedia = function (q) {
    return { matches: false, media: String(q), addListener: function () {}, removeListener: function () {}, addEventListener: function () {}, removeEventListener: function () {} };
  };
  g.requestAnimationFrame = function (cb) { return setTimeout(function () { cb(g.performance.now()); }, 16); };
  g.cancelAnimationFrame = function (id) { clearTimeout(id); };
  g.getSelection = function () { return { toString: function () { return ""; } }; };
  g.scrollTo = function () {};
  g.scroll = function () {};
  g.scrollBy = function () {};
  g.open = function () { return null; };
  g.close = function () {};
  g.focus = function () {};
  g.blur = function () {};
  g.alert = function () {};
  g.confirm = function () { return false; };
  g.prompt = function () { return null; };

  g.MutationObserver = function (cb) { this._cb = cb; };
  g.MutationObserver.prototype.observe = function () {};
  g.MutationObserver.prototype.disconnect = function () {};
  g.MutationObserver.prototype.takeRecords = function () { return []; };

  g.IntersectionObserver = function () {};
  g.IntersectionObserver.prototype.observe = function () {};
  g.IntersectionObserver.prototype.unobserve = function () {};
  g.IntersectionObserver.prototype.disconnect = function () {};
  g.ResizeObserver = g.IntersectionObserver;

  g.Headers = function (init) {
    this._map = {};
    if (init) {
      if (Array.isArray(init)) {
        for (var i = 0; i < init.length; i++) this.set(init[i][0], init[i][1]);
      } else {
        for (var k in init) this.set(k, init[k]);
      }
    }
  };
  g.Headers.prototype.set = function (k, v) { this._map[String(k).toLowerCase()] = String(v); };
  g.Headers.prototype.get = function (k) {
    k = String(k).toLowerCase();
    return Object.prototype.hasOwnProperty.call(this._map, k) ? this._map[k] : null;
  };
  g.Headers.prototype.has = function (k) { return this.get(k) !== null; };

  function makeResponse(raw) {
    return {
      ok: !!raw.ok,
      status: raw.status,
      statusText: raw.statusText || "",
      url: raw.url || "",
      headers: new g.Headers(raw.headers || {}),
      text: function () { return Promise.resolve(String(raw.body || "")); },
      json: function () { return Promise.resolve(JSON.parse(String(raw.body || "null"))); },
      arrayBuffer: function () {
        var s = String(raw.body || "");
        var buf = new ArrayBuffer(s.length);
        var view = new Uint8Array(buf);
        for (var i = 0; i < s.length; i++) view[i] = s.charCodeAt(i) & 255;
        return Promise.resolve(buf);
      },
      clone: function () { return makeResponse(raw); },
    };
  }

  g.fetch = function (input, init) {
    init = init || {};
    var url = typeof input === "string" ? input : (input && input.url) || String(input);
    var method = (init.method || "GET").toUpperCase();
    var headers = [];
    if (init.headers) {
      if (Array.isArray(init.headers)) headers = init.headers;
      else for (var k in init.headers) headers.push([k, String(init.headers[k])]);
    }
    var body = init.body == null ? undefined : String(init.body);
    try {
      return Promise.resolve(makeResponse(native.fetch(url, method, headers, body)));
    } catch (e) {
      return Promise.reject(e);
    }
  };

  g.XMLHttpRequest = function () {
    this.readyState = 0;
    this.status = 0;
    this.statusText = "";
    this.responseText = "";
    this.response = "";
    this.responseURL = "";
    this.onreadystatechange = null;
    this.onload = null;
    this.onerror = null;
    this._headers = [];
    this._responseHeaders = {};
    this._method = "GET";
    this._url = "";
    this._async = true;
  };
  g.XMLHttpRequest.prototype.open = function (method, url, async) {
    this._method = method;
    this._url = url;
    this._async = async !== false;
    this.readyState = 1;
  };
  g.XMLHttpRequest.prototype.setRequestHeader = function (k, v) {
    this._headers.push([String(k), String(v)]);
  };
  g.XMLHttpRequest.prototype.getResponseHeader = function (k) {
    return this._responseHeaders[String(k).toLowerCase()] || null;
  };
  g.XMLHttpRequest.prototype.getAllResponseHeaders = function () {
    var h = this._responseHeaders;
    return Object.keys(h).map(function (k) { return k + ": " + h[k] + "\r\n"; }).join("");
  };
  g.XMLHttpRequest.prototype.abort = function () {};
  g.XMLHttpRequest.prototype.send = function (body) {
    var self = this;
    var run = function () {
      try {
        var raw = native.fetch(self._url, self._method, self._headers, body == null ? undefined : String(body));
        self.status = raw.status;
        self.statusText = raw.statusText || "";
        self._responseHeaders = raw.headers || {};
        self.responseText = String(raw.body || "");
        self.response = self.responseType === "json" ? JSON.parse(self.responseText || "null") : self.responseText;
        self.responseURL = raw.url || self._url;
        self.readyState = 4;
        if (typeof self.onreadystatechange === "function") self.onreadystatechange();
        if (typeof self.onload === "function") self.onload();
      } catch (e) {
        self.readyState = 4;
        if (typeof self.onerror === "function") self.onerror(e);
      }
    };
    if (this._async) setTimeout(run, 0);
    else run();
  };

  if (typeof URL === "undefined") {
    g.URL = function (url, base) {
      var resolved = native.resolve(String(url), base ? String(base) : "");
      this.href = resolved;
      var m = resolved.match(/^(https?:)\/\/([^\/?#]+)([^?#]*)(\?[^#]*)?(#.*)?$/i) || [];
      this.protocol = m[1] || "";
      this.host = m[2] || "";
      this.hostname = (this.host.split(":")[0] || "");
      this.pathname = m[3] || "/";
      this.search = m[4] || "";
      this.hash = m[5] || "";
      this.origin = this.protocol + "//" + this.host;
      this.searchParams = new URLSearchParams(this.search);
    };
    g.URL.prototype.toString = function () { return this.href; };
  }
  if (typeof URLSearchParams === "undefined") {
    g.URLSearchParams = function (init) {
      this._pairs = [];
      if (typeof init === "string") {
        init.replace(/^\?/, "").split("&").forEach(function (part) {
          if (!part) return;
          var i = part.indexOf("=");
          if (i < 0) this._pairs.push([decodeURIComponent(part), ""]);
          else this._pairs.push([decodeURIComponent(part.slice(0, i)), decodeURIComponent(part.slice(i + 1))]);
        }, this);
      }
    };
    g.URLSearchParams.prototype.get = function (k) {
      for (var i = 0; i < this._pairs.length; i++) if (this._pairs[i][0] === k) return this._pairs[i][1];
      return null;
    };
    g.URLSearchParams.prototype.toString = function () {
      return this._pairs.map(function (p) { return encodeURIComponent(p[0]) + "=" + encodeURIComponent(p[1]); }).join("&");
    };
  }

  g.atob = g.atob || function (s) {
    var chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";
    s = String(s).replace(/=+$/, "");
    var out = "";
    for (var bc = 0, bs, buffer, i = 0; (buffer = s.charAt(i++)); ~buffer && (bs = bc % 4 ? bs * 64 + buffer : buffer, bc++ % 4) ? out += String.fromCharCode(255 & bs >> (-2 * bc & 6)) : 0) {
      buffer = chars.indexOf(buffer);
    }
    return out;
  };
  g.btoa = g.btoa || function (s) {
    var chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";
    s = String(s);
    var out = "";
    for (var block, charCode, idx = 0, map = chars; s.charAt(idx | 0) || (map = "=", idx % 1); out += map.charAt(63 & block >> 8 - idx % 1 * 8)) {
      charCode = s.charCodeAt(idx += 3 / 4);
      block = block << 8 | charCode;
    }
    return out;
  };

  // ---- Encoding and hashing -------------------------------------------------

  g.TextEncoder = g.TextEncoder || function TextEncoder() {};
  g.TextEncoder.prototype.encode = g.TextEncoder.prototype.encode || function (value) {
    const s = value === undefined ? "" : String(value);
    const ascii = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) {
      const code = s.charCodeAt(i);
      if (code > 127) {
        const utf8 = unescape(encodeURIComponent(s));
        return Uint8Array.from(utf8, function (c) { return c.charCodeAt(0); });
      }
      ascii[i] = code;
    }
    return ascii;
  };

  const hashes = { "SHA-256": 256, "SHA-384": 384, "SHA-512": 512 };
  g.crypto = {
    // Math.random underneath: enough for page scripts, not for secrets.
    getRandomValues: function (array) {
      const bytes = new Uint8Array(array.buffer, array.byteOffset, array.byteLength);
      for (let i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256);
      return array;
    },
    subtle: {
      digest: function (algorithm, data) {
        try {
          const bits = hashes[String((algorithm && algorithm.name) || algorithm).toUpperCase()];
          if (!bits) throw new Error("unsupported digest algorithm");
          const view = ArrayBuffer.isView(data)
            ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
            : new Uint8Array(data);
          return Promise.resolve(native.sha(bits, view));
        } catch (e) {
          return Promise.reject(e);
        }
      },
    },
  };

  // ---- Blob and Worker ------------------------------------------------------

  const blobs = new Map();
  let nextBlob = 1;

  g.Blob = function Blob(parts, options) {
    const text = (parts || []).map(function (part) {
      return part instanceof g.Blob ? part._text : String(part);
    }).join("");
    method(this, "_text", text);
    this.size = text.length;
    this.type = (options && options.type) || "";
  };
  g.Blob.prototype.text = function () { return Promise.resolve(this._text); };

  g.URL.createObjectURL = function (blob) {
    const url = "blob:" + native.location.origin + "/" + nextBlob++;
    blobs.set(url, blob);
    return url;
  };
  g.URL.revokeObjectURL = function (url) { blobs.delete(String(url)); };

  // There are no threads: a worker is a separate scope that takes turns with the
  // page. Messages are passed by reference rather than cloned.
  g.Worker = function Worker(url) {
    const worker = this;
    const scope = { onmessage: null, onerror: null };
    const timers = new Set();
    let dead = false;

    function later(task) {
      Promise.resolve().then(function () {
        if (dead) return;
        try { task(); } catch (e) { console.error(e); }
      });
    }
    function send(target, type, key, value) {
      later(function () {
        native.hold(); // a worker is active, so the page is not idle yet
        const event = new g.Event(type);
        event[key] = value;
        dispatchEvent.call(target, event);
      });
    }

    scope.self = scope;
    scope.postMessage = function (data) { send(worker, "message", "data", data); };
    scope.addEventListener = addEventListener.bind(scope);
    scope.removeEventListener = removeEventListener.bind(scope);
    scope.close = function () { worker.terminate(); };
    scope.setTimeout = function (fn, ms) {
      const id = g.setTimeout(function () {
        timers.delete(id);
        if (!dead) fn();
      }, ms);
      timers.add(id);
      return id;
    };
    scope.clearTimeout = function (id) {
      timers.delete(id);
      g.clearTimeout(id);
    };

    method(this, "postMessage", function (data) { send(scope, "message", "data", data); });
    method(this, "terminate", function () {
      dead = true;
      timers.forEach(function (id) { g.clearTimeout(id); });
      timers.clear();
    });

    const blob = blobs.get(String(url));
    const source = blob ? blob._text : String(native.fetch(String(url), "GET", [], undefined).body);
    later(function () {
      try {
        new Function("self", "with (self) {\n" + source + "\n}").call(scope, scope);
      } catch (e) {
        send(worker, "error", "message", String(e));
      }
    });
  };
  method(g.Worker.prototype, "addEventListener", addEventListener);
  method(g.Worker.prototype, "removeEventListener", removeEventListener);

  g.Image = function () { return doc.createElement("img"); };
  g.Option = function (text, value) {
    var o = doc.createElement("option");
    if (text) o.textContent = text;
    if (value) o.setAttribute("value", value);
    return o;
  };

  return {
    fire: function (phase) {
      readyState = phase;
      doc.dispatchEvent(new g.Event("readystatechange"));
      if (phase === "interactive") {
        doc.dispatchEvent(new g.Event("DOMContentLoaded", { bubbles: true }));
      } else {
        g.dispatchEvent(new g.Event("load"));
      }
    },
    scriptDone: function (script, external) {
      if (written) {
        const html = written;
        written = "";
        script.insertAdjacentHTML("afterend", html);
      }
      if (external) script.dispatchEvent(new g.Event("load"));
    },
  };
});
