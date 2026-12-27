// ```html blocks on a page being read, drawn in a frame. A fragment shows
// drawn, with its source a click away; a whole document (`<!doctype>`,
// `<html>`) shows as code, with a preview a click away.
//
// What's in a block isn't trusted: it runs no scripts and loads nothing.
// Never add `allow-scripts`: with `allow-same-origin` it would reach the
// page around it.
const SANDBOX = "allow-same-origin allow-popups allow-popups-to-escape-sandbox";
// Ahead of anything in the block, or it wouldn't hold for what's before it.
const POLICY =
  "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'";
const HEAD =
  '<!doctype html><html><head><meta charset="utf-8">' +
  `<meta http-equiv="Content-Security-Policy" content="${POLICY}">` +
  "<style>body{margin:0;display:flow-root}svg,img{max-width:100%;height:auto}</style></head><body>";
const OUTSIDE = /^(https?:\/\/|mailto:)/i;

const isDocument = (src) => /^\s*(<!--[\s\S]*?-->\s*)*<(!doctype|html)\b/i.test(src);

function ready(frame, figure, whole) {
  const page = frame.contentDocument;
  const body = page?.querySelector("body");
  if (!body) return;
  // A fragment reads like the text around it; a document has its own look.
  if (!whole) {
    const theme = getComputedStyle(figure);
    Object.assign(page.documentElement.style, { color: theme.color, font: theme.font, colorScheme: theme.colorScheme });
  }
  // Links open apart from the page, or stay within the block.
  for (const link of page.querySelectorAll("a, area")) {
    link.target = "_blank";
    link.rel = "noopener noreferrer";
    for (const name of ["href", "xlink:href"]) {
      const to = link.getAttribute(name);
      if (to === null) continue;
      if (to.startsWith("#")) link.removeAttribute("target");
      else if (!OUTSIDE.test(to)) link.removeAttribute(name);
    }
  }
  new ResizeObserver(() => {
    const height = Math.ceil(body.getBoundingClientRect().height);
    // Nothing while the source shows instead.
    if (height) frame.style.height = `${height}px`;
  }).observe(body);
}

export function drawHtml(code) {
  const pre = code.parentElement;
  const src = code.textContent;
  const whole = isDocument(src);
  const figure = document.createElement("figure");
  figure.className = "md-html";
  const toggle = document.createElement("button");
  toggle.type = "button";
  let frame = null;
  const show = (drawn) => {
    if (drawn && !frame) {
      frame = document.createElement("iframe");
      frame.setAttribute("sandbox", SANDBOX);
      frame.title = "HTML preview";
      frame.addEventListener("load", () => ready(frame, figure, whole));
      frame.srcdoc = HEAD + src + "</body></html>";
      figure.append(frame);
    }
    if (frame) frame.hidden = !drawn;
    pre.hidden = drawn;
    toggle.textContent = drawn ? "Source" : "Preview";
  };
  toggle.addEventListener("click", () => show(!pre.hidden));
  pre.replaceWith(figure);
  figure.append(toggle, pre);
  show(!whole);
}
