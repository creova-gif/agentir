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

  /* ---------- Responsive chrome — Paper p-8-0 RS-02/03/04 ---------- */

  /* RS-02: at ≤1024 the inline tabs become a hamburger that opens a
     272px drawer over a 42%-ink scrim. Same items, same order. */
  var topbar = document.querySelector(".topbar");
  var tabs = topbar && topbar.querySelector(".tabs");
  if (topbar && tabs) {
    var menuBtn = document.createElement("button");
    menuBtn.type = "button";
    menuBtn.className = "topbar__menu";
    menuBtn.setAttribute("aria-label", "Open navigation");
    menuBtn.setAttribute("aria-expanded", "false");
    menuBtn.innerHTML =
      '<svg width="16" height="12" viewBox="0 0 16 12" aria-hidden="true">' +
      '<rect width="16" height="1.5" rx=".75" fill="currentColor"/>' +
      '<rect y="5.25" width="16" height="1.5" rx=".75" fill="currentColor"/>' +
      '<rect y="10.5" width="16" height="1.5" rx=".75" fill="currentColor"/></svg>';
    topbar.insertBefore(menuBtn, topbar.firstChild);

    var drawer = document.createElement("div");
    drawer.className = "navdrawer";
    drawer.setAttribute("role", "dialog");
    drawer.setAttribute("aria-label", "Console navigation");
    var scrim = document.createElement("div");
    scrim.className = "navdrawer__scrim";
    var sheet = document.createElement("nav");
    sheet.className = "navdrawer__sheet";
    var head = document.createElement("div");
    head.className = "navdrawer__head";
    var headBrand = document.createElement("span");
    headBrand.className = "brand-wordmark";
    headBrand.textContent = "AgentIR";
    var closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "navdrawer__close";
    closeBtn.setAttribute("aria-label", "Close navigation");
    closeBtn.textContent = "×";
    head.appendChild(headBrand);
    head.appendChild(closeBtn);
    sheet.appendChild(head);
    var groupLabel = document.createElement("p");
    groupLabel.className = "navdrawer__label";
    groupLabel.textContent = "Console";
    sheet.appendChild(groupLabel);
    Array.prototype.forEach.call(tabs.querySelectorAll("a.tab"), function (a) {
      var link = document.createElement("a");
      link.className = "navdrawer__link" +
        (a.classList.contains("tab--active") ? " navdrawer__link--active" : "");
      link.href = a.getAttribute("href");
      link.textContent = a.textContent;
      sheet.appendChild(link);
    });
    drawer.appendChild(scrim);
    drawer.appendChild(sheet);
    document.body.appendChild(drawer);

    function drawerOpen(o) {
      drawer.classList.toggle("navdrawer--open", o);
      menuBtn.setAttribute("aria-expanded", o ? "true" : "false");
      if (o) closeBtn.focus();
    }
    menuBtn.addEventListener("click", function () { drawerOpen(true); });
    closeBtn.addEventListener("click", function () { drawerOpen(false); });
    scrim.addEventListener("click", function () { drawerOpen(false); });
    document.addEventListener("keydown", function (e) {
      if (e.key === "Escape" && drawer.classList.contains("navdrawer--open")) {
        e.stopPropagation();
        drawerOpen(false);
        menuBtn.focus();
      }
    });
  }

  /* RS-03/04: mobile gets read-only detail views and stated desktop-only
     notices — removed controls are declared in-UI, never silently hidden. */
  var page = location.pathname.split("/").pop();
  var mqTablet = window.matchMedia("(max-width: 1024px)");

  /* workbench pages ship a notice, not a degraded tool (RS-04) */
  var WORKBENCH = {
    "playground.html": "The compiler workbench — schema editor, mask inspector, live decode — is designed for a keyboard and a wide canvas.",
    "debugger.html": "The mask debugger — step trace, candidate masks, lattice inspector — is designed for a keyboard and a wide canvas."
  };
  var bench = document.querySelector("[data-workbench]");
  if (bench && WORKBENCH[page]) {
    var note = document.createElement("div");
    note.className = "bench-note";
    note.hidden = true;
    note.innerHTML =
      '<span class="page-head__title bench-note__title">' +
      (page === "playground.html" ? "Playground needs a desktop" : "Mask Debugger needs a desktop") +
      '</span>' +
      '<p class="bench-note__body">' + WORKBENCH[page] + "</p>" +
      '<a class="btn btn--primary" href="https://github.com/creova-gif/agentir#readme">Read the docs</a>' +
      '<p class="bench-note__hint">Or keep browsing — Artifacts and Runs are read-only but complete on mobile.</p>';
    bench.parentNode.insertBefore(note, bench);
    function applyBench() {
      var small = mqTablet.matches;
      bench.hidden = small;
      note.hidden = !small;
    }
    mqTablet.addEventListener("change", applyBench);
    applyBench();
  }

  /* read-only banner on detail screens (RS-03): controls absent, stated */
  var desktopOnly = document.querySelectorAll("[data-desktop-only]");
  if (desktopOnly.length) {
    var banner = document.createElement("p");
    banner.className = "notice notice--warn";
    banner.setAttribute("role", "note");
    banner.textContent =
      "Read-only on mobile — debug, export, run and delete live on desktop.";
    banner.hidden = true;
    var anchor = document.querySelector(".main") || document.body;
    anchor.insertBefore(banner, anchor.firstChild);
    function applyReadonly() { banner.hidden = !mqTablet.matches; }
    mqTablet.addEventListener("change", applyReadonly);
    applyReadonly();
  }

  /* RS-02 card lists: stamp each td with its column header so the ≤768
     reflow can render labeled lines — covers async-rendered rows too. */
  function stampLabels(tbl) {
    var heads = [];
    Array.prototype.forEach.call(tbl.querySelectorAll("thead th"), function (th) {
      heads.push(th.textContent.trim());
    });
    if (!heads.length) return;
    Array.prototype.forEach.call(tbl.querySelectorAll("tbody tr"), function (tr) {
      Array.prototype.forEach.call(tr.querySelectorAll("td"), function (td, i) {
        if (heads[i] && !td.hasAttribute("colspan"))
          td.setAttribute("data-label", heads[i]);
      });
    });
  }
  Array.prototype.forEach.call(document.querySelectorAll("table.table"), function (tbl) {
    stampLabels(tbl);
    var tb = tbl.querySelector("tbody");
    if (tb && window.MutationObserver) {
      new MutationObserver(function () { stampLabels(tbl); })
        .observe(tb, { childList: true });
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
