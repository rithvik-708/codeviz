// codeviz landing page: copy buttons, smooth anchors, sticky nav, menu.

// ---------------------------------------------------------------------------
// GitHub repository. Every link marked [data-github] points here; the
// attribute's value is appended (e.g. "#readme", "/blob/main/SPEC.md").
const GITHUB_URL = "https://github.com/rithvik-708/codeviz";
// ---------------------------------------------------------------------------

const COPIED_MS = 1500;
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

for (const link of document.querySelectorAll("[data-github]")) {
  link.href = GITHUB_URL + link.dataset.github;
}

// Copy to clipboard -----------------------------------------------------
const status = document.querySelector("[data-copy-status]");

async function writeClipboard(text) {
  if (navigator.clipboard && window.isSecureContext) {
    await navigator.clipboard.writeText(text);
    return;
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.append(area);
  area.select();
  const ok = document.execCommand("copy");
  area.remove();
  if (!ok) throw new Error("copy failed");
}

for (const button of document.querySelectorAll("[data-copy]")) {
  const label = button.textContent;
  let timer;
  button.addEventListener("click", async () => {
    const source = button.closest("[data-copy-scope]")?.querySelector("[data-copy-src]");
    if (!source) return;
    try {
      await writeClipboard(source.textContent.trim());
    } catch {
      button.textContent = "Press Ctrl+C";
      return;
    }
    button.textContent = "Copied";
    button.classList.add("is-copied");
    if (status) status.textContent = "Copied to clipboard";
    clearTimeout(timer);
    timer = setTimeout(() => {
      button.textContent = label;
      button.classList.remove("is-copied");
      if (status) status.textContent = "";
    }, COPIED_MS);
  });
}

// Mobile menu -----------------------------------------------------------
const toggle = document.querySelector("[data-nav-toggle]");
const links = document.querySelector("[data-nav-links]");

function setMenu(open) {
  if (!toggle || !links) return;
  toggle.setAttribute("aria-expanded", String(open));
  links.classList.toggle("is-open", open);
}

toggle?.addEventListener("click", () => {
  setMenu(toggle.getAttribute("aria-expanded") !== "true");
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && toggle?.getAttribute("aria-expanded") === "true") {
    setMenu(false);
    toggle.focus();
  }
});

// Smooth scrolling for in-page anchors ------------------------------------
document.addEventListener("click", (event) => {
  const link = event.target.closest('a[href^="#"]');
  if (!link) return;
  const id = link.getAttribute("href").slice(1);
  if (!id || link.hasAttribute("data-mockup-link")) return;
  const target = document.getElementById(id);
  if (!target) return;
  event.preventDefault();
  setMenu(false);
  target.scrollIntoView({ behavior: reducedMotion.matches ? "auto" : "smooth", block: "start" });
  if (!target.hasAttribute("tabindex")) target.setAttribute("tabindex", "-1");
  target.focus({ preventScroll: true });
  history.pushState(null, "", "#" + id);
});

// Sticky nav: add the blur once the page has scrolled ----------------------
const header = document.querySelector("[data-header]");
if (header) {
  const onScroll = () => header.classList.toggle("is-scrolled", window.scrollY > 8);
  onScroll();
  window.addEventListener("scroll", onScroll, { passive: true });
}

// Static mockups: nothing submits, the waitlist link goes nowhere yet ------
for (const form of document.querySelectorAll("form[data-mockup]")) {
  form.addEventListener("submit", (event) => event.preventDefault());
}
for (const link of document.querySelectorAll("[data-mockup-link]")) {
  link.addEventListener("click", (event) => event.preventDefault());
}
