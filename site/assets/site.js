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
