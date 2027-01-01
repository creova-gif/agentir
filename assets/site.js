// AgentIR marketing site — progressive enhancement only.
// No JS = fully readable page.

(function () {
  "use strict";

  // Mask lattice: render cells with the design's allowed/blocked/active
  // pattern and a one-shot 60ms stagger (DESIGN_SYSTEM.md motion rules).
  var PATTERN = [
    "allowed", "blocked", "allowed", "blocked",
    "active",  "allowed", "blocked", "allowed",
    "blocked", "blocked", "allowed", "blocked",
    "active",  "blocked", "allowed", "blocked"
  ];

  var lattice = document.getElementById("lattice");
  if (lattice) {
    var reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    PATTERN.forEach(function (state, i) {
      var cell = document.createElement("span");
      cell.className = "lattice__cell lattice__cell--" + state;
      cell.setAttribute("aria-hidden", "true");
      if (!reduced) {
        cell.style.animationDelay = (i * 60) + "ms";
      }
      lattice.appendChild(cell);
    });
  }

  // Dark-panel mini lattice (features page): 24 cells, design pattern.
  var MINI_PATTERN = [
    "allowed", "allowed", "active", "blocked", "blocked", "blocked",
    "allowed", "active",  "blocked", "blocked", "blocked",
    "allowed", "active",  "blocked", "blocked", "blocked",
    "allowed", "active",  "blocked", "blocked", "blocked",
    "allowed"
  ];

  var mini = document.getElementById("mini-lattice");
  if (mini) {
    MINI_PATTERN.forEach(function (state) {
      var cell = document.createElement("span");
      cell.className = "mini-lattice__cell mini-lattice__cell--" + state;
      mini.appendChild(cell);
    });
  }

  // Step lattices (how-it-works): 24 cells each, three design patterns.
  var STEP_PATTERNS = {
    compile: [
      "allowed", "allowed", "blocked", "blocked", "allowed", "allowed",
      "allowed", "active",  "blocked", "allowed", "blocked", "allowed",
      "blocked", "blocked", "allowed", "active",  "blocked", "blocked",
      "allowed", "allowed", "blocked", "blocked", "allowed", "active"
    ],
    mask: [
      "allowed", "blocked", "blocked", "allowed", "allowed", "blocked",
      "blocked", "allowed", "active",  "blocked", "allowed", "blocked",
      "allowed", "blocked", "blocked", "active",  "blocked", "allowed",
      "blocked", "allowed", "allowed", "blocked", "active",  "allowed"
    ],
    jump: [
      "blocked", "blocked", "allowed", "allowed", "blocked", "blocked",
      "allowed", "active",  "allowed", "blocked", "allowed", "blocked",
      "allowed", "allowed", "active",  "allowed", "blocked", "blocked",
      "blocked", "allowed", "allowed", "active",  "allowed", "allowed"
    ]
  };

  document.querySelectorAll(".step-lattice").forEach(function (el) {
    var pattern = STEP_PATTERNS[el.getAttribute("data-pattern")] || STEP_PATTERNS.mask;
    pattern.forEach(function (state) {
      var cell = document.createElement("span");
      cell.className = "step-lattice__cell step-lattice__cell--" + state;
      el.appendChild(cell);
    });
  });

  // RS-01 mobile nav: ≤1024 the inline links collapse to a hamburger
  // that opens a right-side sheet with the same links + action pair.
  var nav = document.querySelector(".nav");
  var navLinks = nav && nav.querySelector(".nav__links");
  var navActions = nav && nav.querySelector(".nav__actions");
  if (nav && navLinks) {
    var menuBtn = document.createElement("button");
    menuBtn.type = "button";
    menuBtn.className = "nav__menu";
    menuBtn.setAttribute("aria-label", "Open menu");
    menuBtn.setAttribute("aria-expanded", "false");
    menuBtn.innerHTML =
      '<svg width="16" height="12" viewBox="0 0 16 12" aria-hidden="true">' +
      '<rect width="16" height="1.5" rx=".75" fill="currentColor"/>' +
      '<rect y="5.25" width="16" height="1.5" rx=".75" fill="currentColor"/>' +
      '<rect y="10.5" width="16" height="1.5" rx=".75" fill="currentColor"/></svg>';
    nav.appendChild(menuBtn);

    var sheet = document.createElement("div");
    sheet.className = "navsheet";
    sheet.setAttribute("role", "dialog");
    sheet.setAttribute("aria-label", "Site menu");
    var scrim = document.createElement("div");
    scrim.className = "navsheet__scrim";
    var panel = document.createElement("nav");
    panel.className = "navsheet__panel";
    panel.setAttribute("aria-label", "Menu");
    var head = document.createElement("div");
    head.className = "navsheet__head";
    var headBrand = document.createElement("span");
    headBrand.className = "nav__wordmark";
    headBrand.textContent = "AgentIR";
    var closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "navsheet__close";
    closeBtn.setAttribute("aria-label", "Close menu");
    closeBtn.textContent = "×";
    head.appendChild(headBrand);
    head.appendChild(closeBtn);
    panel.appendChild(head);
    navLinks.querySelectorAll("a").forEach(function (a) {
      var link = document.createElement("a");
      link.className = "navsheet__link";
      link.href = a.getAttribute("href");
      link.textContent = a.textContent;
      panel.appendChild(link);
    });
    if (navActions) {
      var actWrap = document.createElement("div");
      actWrap.className = "navsheet__actions";
      navActions.querySelectorAll("a").forEach(function (a) {
        actWrap.appendChild(a.cloneNode(true));
      });
      panel.appendChild(actWrap);
    }
    sheet.appendChild(scrim);
    sheet.appendChild(panel);
    document.body.appendChild(sheet);

    function sheetOpen(o) {
      sheet.classList.toggle("navsheet--open", o);
      menuBtn.setAttribute("aria-expanded", o ? "true" : "false");
      if (o) closeBtn.focus();
    }
    menuBtn.addEventListener("click", function () { sheetOpen(true); });
    closeBtn.addEventListener("click", function () { sheetOpen(false); });
    scrim.addEventListener("click", function () { sheetOpen(false); });
    panel.addEventListener("click", function (e) {
      if (e.target.closest("a")) sheetOpen(false);
    });
    document.addEventListener("keydown", function (e) {
      if (e.key === "Escape" && sheet.classList.contains("navsheet--open")) {
        sheetOpen(false);
        menuBtn.focus();
      }
    });
  }

  // pip-install CTA: click to copy command.
  var installBtn = document.getElementById("install-btn");
  if (installBtn && navigator.clipboard) {
    installBtn.addEventListener("click", function () {
      var text = installBtn.getAttribute("data-copy") || "";
      navigator.clipboard.writeText(text).then(function () {
        installBtn.classList.add("is-copied");
        setTimeout(function () {
          installBtn.classList.remove("is-copied");
        }, 1400);
      });
    });
  }
})();
