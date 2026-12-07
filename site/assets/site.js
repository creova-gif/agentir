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
