// Rendered Markdown being read (markdo's HTML, in an element with the
// class `md-doc`): code blocks highlighted like the editor highlights them
// (code.js), Mermaid diagrams drawn (mermaid.js), ```html blocks drawn
// (html.js), and equations set by
// KaTeX (typeset.js). Call `watch()` once; from then on they're done as
// they appear, wherever rendered Markdown shows. Each language, the
// diagram drawer and KaTeX are only fetched once a page has one.

import { addStyles } from "./styles.js";
import { typesetWithin } from "./typeset.js";

// pulldown-cmark writes a fenced block as <pre><code class="language-x">.
const BLOCKS = ".md-doc pre > code[class*='language-']:not([data-md-code])";

// Fetched only once there's a code block, or a diagram: this file is all
// that loads with the page.
let codeModule = null;
let mermaid = null;
const loadCode = () => (codeModule ||= import("./code.js"));
const loadMermaid = () => (mermaid ||= import("./mermaid.js"));
let htmlModule = null;
const loadHtml = () => (htmlModule ||= import("./html.js"));

function languageOf(code) {
  for (const cls of code.classList) if (cls.startsWith("language-")) return cls.slice("language-".length);
  return "";
}

async function drawDiagram(code) {
  const pre = code.parentElement;
  const src = code.textContent;
  const { drawMermaid } = await loadMermaid();
  if (!pre.isConnected || code.textContent !== src) return;
  const { svg, error } = drawMermaid(src);
  const figure = document.createElement("div");
  figure.className = "md-mermaid";
  if (svg) {
    // Cleaned by mermaid.js: nothing in it runs or loads anything.
    figure.innerHTML = svg;
    figure.setAttribute("aria-label", "Diagram");
    pre.replaceWith(figure);
  } else {
    figure.classList.add("md-mermaid-failed");
    figure.textContent = error;
    pre.after(figure);
  }
}

function doBlocks(root) {
  for (const code of root.querySelectorAll(BLOCKS)) {
    const lang = languageOf(code);
    const kind = lang.toLowerCase();
    // Still being written: drawn once it's whole, not at every change.
    if (kind === "html" && code.closest("[data-md-writing]")) continue;
    code.setAttribute("data-md-code", "");
    const highlight = () => loadCode().then((mod) => mod.highlightElement(code, lang));
    const job =
      kind === "mermaid"
        ? drawDiagram(code)
        : kind === "html"
          ? loadHtml().then((mod) => {
              if (!code.isConnected) return;
              mod.drawHtml(code);
              return highlight();
            })
          : highlight();
    job.catch(() => {});
  }
}

let watching = false;

// Does every code block and equation there is, and every one that shows up
// later; and puts markdo.css in the page, unless `styles` is false.
export function watch({ styles = true } = {}) {
  if (watching) return;
  watching = true;
  if (styles) addStyles();
  let queued = false;
  const run = () => {
    queued = false;
    doBlocks(document);
    typesetWithin(document);
  };
  new MutationObserver((records) => {
    if (queued) return;
    // The editors' own changes are theirs (they highlight their own code).
    const outside = records.some(
      (r) => (r.type === "attributes" || r.addedNodes.length) && !r.target.closest?.(".cm-editor"),
    );
    if (!outside) return;
    queued = true;
    requestAnimationFrame(run);
  }).observe(document.body, { childList: true, subtree: true, attributeFilter: ["data-md-writing"] });
  run();
}
