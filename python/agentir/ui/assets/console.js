/* AgentIR console — shared chrome.
   ⌘K / Ctrl+K opens a command palette over the console's screens.
   Esc closes it. Pages may define window.AGENTIR_ACTIONS to add
   page-local commands (each: {label, hint, run}). */
(function () {
  "use strict";

  var PAGES = [
    { label: "Console index",      hint: "index",       href: "index.html" },
    { label: "Onboarding",         hint: "first run",   href: "onboarding.html" },
    { label: "Playground",         hint: "decode",      href: "playground.html" },
    { label: "Mask debugger",      hint: "trace",       href: "debugger.html" },
    { label: "Artifacts",          hint: ".air store",  href: "artifacts.html" },
    { label: "Benchmarks / runs",  hint: "run log",     href: "benchmarks.html" },
    { label: "Settings",           hint: "local",       href: "settings.html" },
    { label: "Members & roles",    hint: "workspace",   href: "members.html" },
    { label: "API & integrations", hint: "endpoints",   href: "apikeys.html" },
    { label: "What's new",         hint: "changelog",   href: "whatsnew.html" },
    { label: "Audit log",          hint: "events",      href: "audit.html" },
    { label: "Security",           hint: "deployment",  href: "security.html" },
    { label: "Governance",         hint: "retention",   href: "governance.html" },
    { label: "Usage",              hint: "aggregates",  href: "billing.html" },
  ];

  var root = null, input = null, list = null, items = [], sel = 0;

  function build() {
    root = document.createElement("div");
    root.className = "cmdk";
    root.hidden = true;
    root.setAttribute("role", "dialog");
    root.setAttribute("aria-label", "Command palette");
    var box = document.createElement("div");
    box.className = "cmdk__box";
    input = document.createElement("input");
    input.className = "cmdk__input";
    input.type = "text";
    input.placeholder = "go to…";
    input.setAttribute("aria-label", "Filter commands");
    list = document.createElement("div");
    list.className = "cmdk__list";
    list.setAttribute("role", "listbox");
    box.appendChild(input);
    box.appendChild(list);
    root.appendChild(box);
    document.body.appendChild(root);
    input.addEventListener("input", render);
    input.addEventListener("keydown", onKeys);
    root.addEventListener("mousedown", function (e) {
      if (e.target === root) close();
    });
  }

  function commands() {
    var extra = Array.isArray(window.AGENTIR_ACTIONS) ? window.AGENTIR_ACTIONS : [];
    return PAGES.concat(extra).map(function (c) {
      return { label: c.label, hint: c.hint || "", href: c.href, run: c.run };
    });
  }

  function render() {
    var q = (input.value || "").trim().toLowerCase();
    items = commands().filter(function (c) {
      return !q || c.label.toLowerCase().indexOf(q) !== -1 ||
             (c.hint && c.hint.toLowerCase().indexOf(q) !== -1);
    });
    sel = 0;
    list.innerHTML = "";
    items.forEach(function (c, i) {
      var el = document.createElement("div");
      el.className = "cmdk__item" + (i === sel ? " cmdk__item--sel" : "");
      el.setAttribute("role", "option");
      var lab = document.createElement("span");
      lab.textContent = c.label;
      el.appendChild(lab);
      if (c.hint) {
        var h = document.createElement("span");
        h.className = "mono";
        h.textContent = c.hint;
        el.appendChild(h);
      }
      el.addEventListener("mousedown", function (e) { e.preventDefault(); pick(i); });
      list.appendChild(el);
    });
    if (!items.length) {
      var empty = document.createElement("div");
      empty.className = "cmdk__item";
      empty.textContent = "no matches";
      list.appendChild(empty);
    }
  }

  function open() {
    if (!root) build();
    root.hidden = false;
    input.value = "";
    render();
    input.focus();
  }

  function close() {
    if (root) root.hidden = true;
  }

  function pick(i) {
    var c = items[i];
    if (!c) return;
    close();
    if (c.run) c.run();
    else if (c.href) location.href = c.href;
  }

  function onKeys(e) {
    if (e.key === "Escape") { e.preventDefault(); close(); }
    else if (e.key === "ArrowDown") {
      e.preventDefault();
      sel = Math.min(sel + 1, items.length - 1);
      repaintSel();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      sel = Math.max(sel - 1, 0);
      repaintSel();
    } else if (e.key === "Enter") {
      e.preventDefault();
      pick(sel);
    }
  }

  function repaintSel() {
    var kids = list.children;
    for (var i = 0; i < kids.length; i++)
      kids[i].classList.toggle("cmdk__item--sel", i === sel);
    var el = kids[sel];
    if (el && el.scrollIntoView) el.scrollIntoView({ block: "nearest" });
  }

  document.addEventListener("keydown", function (e) {
    if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey &&
        (e.key === "k" || e.key === "K")) {
      e.preventDefault();
      if (root && !root.hidden) close(); else open();
    } else if (e.key === "Escape" && root && !root.hidden) {
      close();
    }
  });

  /* endpoint chip — driven by /api/config on every screen so "local"
     means the engine actually answered, not a static label */
  var chip = document.querySelector(".topbar .endpoint-chip");
  if (chip) {
    fetch("/api/config").then(function (r) { return r.json(); }).then(function (cfg) {
      var v = cfg.env && cfg.env.agentir ? cfg.env.agentir : "agentir";
      chip.innerHTML = "";
      var dot = document.createElement("span");
      dot.className = "endpoint-chip__dot";
      chip.appendChild(dot);
      chip.appendChild(document.createTextNode("local · " + v));
    }).catch(function () {
      chip.innerHTML = "";
      var dot = document.createElement("span");
      dot.className = "endpoint-chip__dot endpoint-chip__dot--warn";
      chip.appendChild(dot);
      chip.appendChild(document.createTextNode("API unreachable"));
    });
  }
})();
